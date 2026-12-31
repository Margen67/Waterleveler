// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use super::signatures::detours_round_trip;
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

/// Virtual addresses of every match of `sig` in the executable segments of a 64-bit ELF.
pub(crate) fn elf_matches(d: &[u8], sig: &str) -> Vec<usize> {
    let rd = |o: usize, n: usize| {
        usize::try_from(u64::from_le_bytes({
            let mut b = [0u8; 8];
            b[..n].copy_from_slice(&d[o..o + n]);
            b
        }))
        .unwrap()
    };
    assert_eq!(&d[..4], b"\x7fELF");
    let (phoff, phentsize, phnum) = (rd(0x20, 8), rd(0x36, 2), rd(0x38, 2));
    let mut out = Vec::new();
    for i in 0..phnum {
        let ph = phoff + i * phentsize;
        if rd(ph, 4) == 1 && rd(ph + 4, 4) & 1 != 0 {
            let (off, va, filesz) = (rd(ph + 8, 8), rd(ph + 0x10, 8), rd(ph + 0x20, 8));
            out.extend(
                find_sig(&d[off..off + filesz], sig)
                    .into_iter()
                    .map(|m| va + m),
            );
        }
    }
    out
}

#[test]
pub(crate) fn linux_signatures_are_unique_in_server_so() {
    use linux_sigs as l;
    for build in &BUILDS {
        let Some(d) = build.server() else {
            eprintln!("{} not set; skipping", build.server_env);
            continue;
        };
        let sigs = [
            ("SetWaterLevel", l::SIG.to_string()),
            ("FluidEndTouch", l::FLUID_END_TOUCH_SIG.to_string()),
            ("UTIL_BubbleTrail", l::BUBBLE_TRAIL_SIG.to_string()),
            ("physenv user", l::PHYSENV_SIG.to_string()),
        ];
        for (name, sig) in sigs {
            let m = elf_matches(&d, &sig);
            assert_eq!(m.len(), 1, "{}: {name}: {} matches", build.name, m.len());
        }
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
        base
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
        let base = map_elf(d);
        // the executable segments back to r-x so the real make_writable path is used
        extern "C" {
            fn mprotect(addr: *mut c_void, len: usize, prot: i32) -> i32;
        }
        let text = scan_sig(base, l::SIG).expect("SetWaterLevel");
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

        // the global, decoded from the match (the tests build with the Windows constants, so
        // the Linux signature is passed explicitly)
        let env = scan_sig(base, l::PHYSENV_SIG).expect("physenv user");
        let physenv = only_global(&decode_match(env, l::PHYSENV_SIG)).unwrap();
        assert!(elf_is_data(d, physenv - base as usize), "{}", build.name);
        // the other hooked prologues can be detoured and restored
        for sig in [l::BUBBLE_TRAIL_SIG, l::FLUID_END_TOUCH_SIG] {
            let at = scan_sig(base, sig).expect("matches once");
            let before = std::slice::from_raw_parts(at, 32).to_vec();
            let detour = install_detour(at, hook_set_water_level as *const (), &slot)
                .unwrap_or_else(|why| panic!("{}: detour of {sig}: {why:?}", build.name));
            assert_ne!(std::slice::from_raw_parts(at, 5), &before[..5]);
            drop(detour);
            assert_eq!(std::slice::from_raw_parts(at, 32), &before[..]);
        }
    }
}

/// The fleck patch on the Linux builds: one signature matches, once, and ends in the
/// conditional jump of the stated length (`jbe rel32` / `jg rel8`), which goes to the early
/// return `mov byte ptr [reg+disp32], 1` (or past it).
#[test]
pub(crate) fn linux_fleck_signature_matches_once_per_build() {
    let want = [("dev branch", 0usize), ("x86-64 branch", 1)];
    for (name, which) in want {
        let build = BUILDS.iter().find(|b| b.name == name).unwrap();
        let Some(d) = build.client() else {
            eprintln!("{} not set; skipping", build.client_env);
            continue;
        };
        for (i, (sig, len)) in linux_sigs::FLECK_SIGS.iter().enumerate() {
            let m = elf_matches(&d, sig);
            assert_eq!(m.len(), usize::from(i == which), "{name}: sig {i}");
            let Some(&at) = m.first() else { continue };
            let jump = at + sig.split_whitespace().count() - len;
            let bytes = unsafe { std::slice::from_raw_parts(map_elf(&d).add(jump), 6) };
            if *len == 6 {
                assert_eq!(&bytes[..2], [0x0F, 0x86], "{name}: jbe");
            } else {
                assert_eq!(bytes[0], 0x7F, "{name}: jg");
            }
            unsafe {
                let base = map_elf(&d);
                let start = function_start(base.add(at)).expect("CreateWaterEffects");
                let add = add_particle_of(start).expect("its AddParticle call");
                // `push rbp; add rdi, 0x10`
                assert_eq!(
                    std::slice::from_raw_parts(add, 5),
                    [0x55, 0x48, 0x83, 0xC7, 0x10],
                    "{name}"
                );
                detours_round_trip([start, add]);
            }
        }
    }
}
