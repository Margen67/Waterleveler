// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use super::signatures::{fleck_patches_round_trip, prune_calls_are_found, ripple_is_found};
use super::*;

/// A real 64-bit Linux build the tests can run against. The files come from the environment (a
/// build whose variables are unset is skipped). No addresses: they change with every update.
pub(crate) struct Build {
    pub(crate) name: &'static str,
    server_env: &'static str,
    client_env: &'static str,
}

pub(crate) const BUILDS: [Build; 3] = [
    Build {
        name: "dev branch",
        server_env: "SERVER_SO_X64",
        client_env: "CLIENT_SO_X64",
    },
    Build {
        name: "x86-64 branch",
        server_env: "SERVER_SO_X86_64",
        client_env: "CLIENT_SO_X86_64",
    },
    // The x86-64 branch's `server_client.so`, the one the game client loads (the client
    // library is the same).
    Build {
        name: "x86-64 branch, client's server",
        server_env: "SERVER_SO_X86_64_CLIENT",
        client_env: "CLIENT_SO_X86_64",
    },
];

impl Build {
    pub(crate) fn server(&self) -> Option<Vec<u8>> {
        std::fs::read(std::env::var(self.server_env).ok()?).ok()
    }

    pub(crate) fn client(&self) -> Option<Vec<u8>> {
        std::fs::read(std::env::var(self.client_env).ok()?).ok()
    }
}

/// Whether `rva` is in a writable segment (the file's or its zeroed tail): where the engine's
/// variables and GOT slots are.
pub(crate) fn elf_is_data(d: &[u8], rva: usize) -> bool {
    let rd = |o: usize, n: usize| {
        let mut b = [0u8; 8];
        b[..n].copy_from_slice(&d[o..o + n]);
        usize::try_from(u64::from_le_bytes(b)).unwrap()
    };
    let (phoff, phentsize, phnum) = (rd(0x20, 8), rd(0x36, 2), rd(0x38, 2));
    (0..phnum).map(|i| phoff + i * phentsize).any(|ph| {
        let va = rd(ph + 0x10, 8);
        rd(ph, 4) == 1 && rd(ph + 4, 4) & 2 != 0 && (va..va + rd(ph + 0x28, 8)).contains(&rva)
    })
}

/// Maps the `PT_LOAD` segments of a 64-bit ELF into one anonymous region at their virtual
/// addresses (no relocations, nothing is executed) and returns its base.
pub(crate) unsafe fn map_elf(d: &[u8]) -> *mut u8 {
    unsafe { map_elf_sized(d).0 }
}

/// The same, with the region's size.
pub(crate) unsafe fn map_elf_sized(d: &[u8]) -> (*mut u8, usize) {
    unsafe {
        let rd = |o: usize, n: usize| {
            let mut b = [0u8; 8];
            b[..n].copy_from_slice(&d[o..o + n]);
            usize::try_from(u64::from_le_bytes(b)).unwrap()
        };
        let (phoff, phentsize, phnum) = (rd(0x20, 8), rd(0x36, 2), rd(0x38, 2));
        let mut end = 0;
        for i in 0..phnum {
            let ph = phoff + i * phentsize;
            if rd(ph, 4) == 1 {
                end = end.max(rd(ph + 0x10, 8) + rd(ph + 0x28, 8));
            }
        }
        let size = end.div_ceil(4096) * 4096;
        let base = mmap(std::ptr::null_mut(), size, 7, 0x22, -1, 0).cast::<u8>();
        assert!(base as isize != -1);
        for i in 0..phnum {
            let ph = phoff + i * phentsize;
            if rd(ph, 4) == 1 {
                let (off, va, filesz) = (rd(ph + 8, 8), rd(ph + 0x10, 8), rd(ph + 0x20, 8));
                std::ptr::copy_nonoverlapping(d[off..].as_ptr(), base.add(va), filesz);
            }
        }
        (base, size)
    }
}

#[test]
pub(crate) fn linux_patches_install_on_the_mapped_server_so() {
    for build in &BUILDS {
        match build.server() {
            Some(d) => unsafe { patches_install(build, &d) },
            None => eprintln!("{} not set; skipping", build.server_env),
        }
    }
}

unsafe fn patches_install(build: &Build, d: &[u8]) {
    use linux_sigs as l;
    unsafe {
        let (base, size) = map_elf_sized(d);
        // the executable segments back to r-x so the real make_writable path is used
        extern "C" {
            fn mprotect(addr: *mut c_void, len: usize, prot: i32) -> i32;
        }
        let text = find_set_water_level(base).expect(build.name);
        let lookup = EDICT_LOOKUPS[if build.name.contains("dev") { 1 } else { 2 }];
        edict_lookup_is_in(std::slice::from_raw_parts(base, size), lookup.0);
        let page = (text as usize & !4095) as *mut c_void;
        assert_eq!(mprotect(page, 4096, 5), 0, "r-x");

        let before = std::slice::from_raw_parts(text, 32).to_vec();
        let slot = std::sync::atomic::AtomicUsize::new(0);
        let detour = install_detour(text, hook_set_water_level as *const (), &slot)
            .expect("detour SetWaterLevel");
        assert_ne!(slot.load(Ordering::SeqCst), 0, "trampoline recorded");
        assert_ne!(std::slice::from_raw_parts(text, 5), &before[..5]);
        // the page is r-x again
        let perms = std::fs::read_to_string("/proc/self/maps").unwrap();
        let line = perms
            .lines()
            .find(|l| {
                let (lo, hi) = l
                    .split_whitespace()
                    .next()
                    .unwrap()
                    .split_once('-')
                    .unwrap();
                (usize::from_str_radix(lo, 16).unwrap()..usize::from_str_radix(hi, 16).unwrap())
                    .contains(&(text as usize))
            })
            .unwrap();
        assert_eq!(line.split_whitespace().nth(1), Some("r-xp"));
        drop(detour);
        assert_eq!(std::slice::from_raw_parts(text, 32), &before[..]);

        // the other hooked functions can be detoured and restored
        let (end_touch, flags, event) = find_fluid_end_touch(base).expect(build.name);
        assert_eq!((flags, event), (0x1c0, 0x2f0 / 8), "{}", build.name);
        let bubble = scan_sig(base, l::BUBBLE_TRAIL_SIG).expect(build.name);
        assert_eq!(function_start(base, bubble), Ok(bubble), "{}", build.name);
        let start_touch = find_fluid_start_touch(base, flags).expect(build.name);
        let collide = find_should_collide(base).expect(build.name);
        for at in [end_touch, start_touch, bubble, collide] {
            // push rbp, or test rsi, rsi before it
            let code = std::slice::from_raw_parts(at, 3);
            let starts = code[0] == 0x55 || code == [0x48, 0x85, 0xF6];
            assert!(starts, "{}: {code:02x?}", build.name);
            let before = std::slice::from_raw_parts(at, 32).to_vec();
            let detour = install_detour(at, hook_set_water_level as *const (), &slot)
                .unwrap_or_else(|why| panic!("{}: detour: {why:?}", build.name));
            assert_ne!(std::slice::from_raw_parts(at, 5), &before[..5]);
            drop(detour);
            assert_eq!(std::slice::from_raw_parts(at, 32), &before[..]);
        }
    }
}

/// The fleck patches on the Linux clients.
#[test]
pub(crate) fn linux_fleck_patches_go_in_and_out() {
    let _g = TEST_LOCK.lock_unpoisoned();
    for build in &BUILDS[..2] {
        let Some(d) = build.client() else {
            eprintln!("{} not set; skipping", build.client_env);
            continue;
        };
        unsafe {
            fleck_patches_round_trip(
                map_elf(&d),
                linux_sigs::FLECK_SIG,
                &[0x55, 0x48, 0x83, 0xC7, 0x10],
            );
        };
    }
}

#[test]
pub(crate) fn linux_prune_calls_are_found() {
    for build in &BUILDS[..2] {
        let Some(d) = build.client() else {
            eprintln!("{} not set; skipping", build.client_env);
            continue;
        };
        unsafe { prune_calls_are_found(map_elf(&d), linux_sigs::PRUNE_SIG) };
    }
}

#[test]
pub(crate) fn linux_ring_of_a_splash_is_found() {
    for build in &BUILDS[..2] {
        let Some(d) = build.client() else {
            eprintln!("{} not set; skipping", build.client_env);
            continue;
        };
        unsafe { ripple_is_found(map_elf(&d), linux_sigs::RIPPLE_SIG) };
    }
}
