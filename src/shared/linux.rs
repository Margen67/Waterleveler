// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use std::ffi::{c_int, c_void, CStr, CString};

/// The 64-bit Linux server's and client's signatures. Always compiled (the tests check them
/// against the real `server.so` and `client.so`), used only by the Linux build.
#[cfg(any(feature = "server", feature = "client"))]
#[allow(dead_code)]
pub(crate) mod linux_sigs {
    /// The engine (`engine_srv.so`, `engine.so`): where the map loader reaches the collision
    /// data. The dev branch takes its address with a `lea`; the x86-64 branch loads it from the
    /// GOT. Both then read the world model at `+0xd8`, which `linux_collision_slot` checks.
    pub(crate) const COLLISION_DATA_SIG: &str = concat!(
        "4C 8D 2D ?? ?? ?? ?? 4C 89 EF E8 ?? ?? ?? ?? 80 3B 00 75 ?? 41 C7 04 24 00 00 00 00 \
    48 8B 05 ?? ?? ?? ??",
        " | ",
        "48 8B 1D ?? ?? ?? ?? 4C 89 E6 48 8D 7B 08 E8 ?? ?? ?? ?? 85 C0 75 ?? 45 84 F6 75 ?? \
    48 89 DF E8 ?? ?? ?? ?? 4D 85 E4 74 ?? 41 80 3C 24 00 75 ?? 41 C7 45 00 00 00 00 00 \
    48 8B 83 D8 00 00 00",
    );
    /// `client.so`: `C_BasePlayer::CreateWaterEffects`' `GetWaterLevel() < 3` check, each with the
    /// length of the conditional jump that ends the match. The dev branch compares the byte
    /// itself (`cmp byte ptr [rdi+disp32], 2; jbe early_return`, 6 bytes); the x86-64 branch
    /// loads it first (`movzx eax, byte ptr [rdi+disp32]; cmp eax, 2; jg create`, 2 bytes).
    pub(crate) const FLECK_SIGS: [(&str, usize); 2] = [
        ("48 83 EC ?? 80 BF ?? ?? ?? ?? 02 0F 86 ?? ?? ?? ??", 6),
        ("48 83 EC ?? 0F B6 87 ?? ?? ?? ?? 83 F8 02 7F ??", 2),
    ];
    pub(crate) const SIG: &str =
        concat!(
        "55 48 89 E5 41 56 41 55 41 54 41 89 F4 53 44 0F B6 AF ?? ?? 00 00 \
                       48 89 FB 41 38 F5 74 17 48 8B 07 48 8D B7 ?? ?? 00 00 FF 90 ?? ?? 00 00 \
                       44 88 A3 ?? ?? 00 00",
        " | ",
        "55 48 89 E5 41 56 41 55 41 54 41 89 F4 53 48 89 FB 0F B6 87 ?? ?? 00 00 40 38 F0 44 0F B6 E8 74 ?? 48 8B 07 48 8D B7 ?? ?? 00 00 FF 90 ?? ?? 00 00 44 88 A3 ?? ?? 00 00",
    );
    pub(crate) const FLUID_END_TOUCH_SIG: &str =
        concat!(
        "55 48 85 F6 48 89 E5 41 56 49 89 D6 41 55 41 54 53 8B 87 F0 01 00 00 \
    48 89 FB 8D 50 01 89 97 F0 01 00 00 74 ?? 4D 85 F6 74 ?? 48 8B 06 49 89 F4 48 89 F7 \
    FF 90 90 00 00 00 48 85 C0 49 89 C5 74 ?? 48 89 C6 48 89 DF E8 ?? ?? ?? ?? 0F 2F 05 \
    ?? ?? ?? ?? 73 ?? 49 8B 45 00 4C 89 F7 41 81 A5 ?? ?? 00 00 FF FF F7 FF 4C 8B A0 F0 \
    02 00 00 49 8B 06 FF 50 38 48 63 D0 BE 01 00 00 00 4C 89 EF 41 FF D4 8B 83 F0 01 00 00",
        " | ",
        "55 48 89 E5 41 56 41 55 41 54 49 89 F4 53 48 89 FB 8B 87 F0 01 00 00 83 C0 01 48 85 F6 89 87 F0 01 00 00 75 ?? 83 E8 01 89 83 F0 01 00 00 5B 41 5C 41 5D 41 5E 5D C3 66 0F 1F 84 00 00 00 00 00 48 85 D2 49 89 D5 74 ?? 48 8B 06 48 89 F7 FF 90 90 00 00 00 48 85 C0 49 89 C6 74 ?? 48 89 C6 48 89 DF E8 ?? ?? ?? ?? 0F 2F 05 ?? ?? ?? ?? 73 ?? 41 81 A6 ?? ?? 00 00 FF FF F7 FF 4C 89 EF 49 8B 06 4C 8B A0 F0 02 00 00 49 8B 45 00 FF 50 38 48 63 D0 BE 01 00 00 00 4C 89 F7",
    );
    pub(crate) const BUBBLE_TRAIL_SIG: &str =
        concat!(
        "55 48 89 E5 41 57 41 56 41 55 41 89 D5 41 54 49 89 F4 53 48 89 FB 48 83 EC 68 \
    F3 0F 10 47 08 F3 0F 10 0D ?? ?? ?? ?? F3 0F 58 C8 E8 ?? ?? ?? ?? F3 0F 10 0D ?? ?? ?? ?? \
    4C 89 E7 0F 28 D0 F3 41 0F 10 44 24 08 F3 0F 5C 53 08",
        " | ",
        "55 48 89 E5 41 57 41 56 41 89 D6 41 55 41 54 49 89 F4 53 48 89 FB 48 83 EC 68 F3 0F 10 47 08 F3 0F 10 0D ?? ?? ?? ?? F3 0F 58 C8 E8 ?? ?? ?? ?? F3 0F 10 0D ?? ?? ?? ?? 4C 89 E7 0F 28 D0 F3 41 0F 10 44 24 08 F3 0F 5C 53 08",
    );
    // The multiplayer effects; see `server/effects.rs`.
    /// x86-64 branch: `CBaseEntity::ShouldDrawUnderwaterBulletBubbles`, which this build does not
    /// inline, up to its water level test.
    pub(crate) const WATER_GATE_FN_SIG: &str =
        "48 8B 05 ?? ?? ?? ?? 48 8B 00 83 78 1C 01 74 ?? 31 C0 C3 0F 1F 44 00 00 55 31 F6 31 FF \
        48 89 E5 E8 ?? ?? ?? ?? 48 85 C0 74 ?? 80 B8 ?? ?? 00 00 03";
    /// Dev branch, where it is inlined: `lea rax,[&gpGlobals]; mov rax,[rax];
    /// cmp [rax+maxClients],1; je block`. Several places match; the two wanted have
    /// `WATER_GATE_TARGET_SIG` behind the `je`.
    pub(crate) const WATER_GATE_SIG: &str =
        "48 8D 05 ?? ?? ?? ?? 48 8B 00 83 78 1C 01 0F 84 ?? ?? ?? ??";
    /// `UTIL_GetLocalPlayer(0, 0)` and its water level test.
    pub(crate) const WATER_GATE_TARGET_SIG: &str =
        "31 F6 31 FF E8 ?? ?? ?? ?? 48 85 C0 0F 84 ?? ?? ?? ?? 80 B8 ?? ?? 00 00 03";
    pub(crate) const FIRE_BULLETS_SIG: &str = concat!(
        "55 66 0F EF C0 48 89 E5 41 57 49 89 FF 41 56 41 55 \
        41 54 53 48 81 EC ?? ?? ?? ?? 48 8B 06 48 89 85 ?? ?? ?? ?? 48 8B 46 08",
        " | ",
        "55 48 89 E5 41 57 41 56 49 89 FE 41 55 41 54 53 48 81 EC ?? ?? ?? ?? 48 8B 06 \
        48 89 85 ?? ?? ?? ?? 48 8B 46 08 48 89 85 ?? ?? ?? ?? 48 8B 46 10 48 89 85 ?? ?? ?? ?? \
        48 8B 46 18 48 89 85 ?? ?? ?? ?? 48 8B 46 20",
    );
    pub(crate) const DISPATCH_EFFECT_SIG: &str = concat!(
        "55 48 89 E5 41 56 41 55 4C 8D 35 ?? ?? ?? ?? \
        49 89 FD 41 54 4C 8D 65 A0 53 4C 89 E7 48 89 F3 48 83 EC 40 E8 ?? ?? ?? ?? 48 89 DE \
        4C 89 E7 4C 89 75 A0 E8 ?? ?? ?? ?? 48 8D 05 ?? ?? ?? ?? 49 89 D8 4C 89 E9 48 89 DA \
        4C 89 E6 66 0F EF C0 48 8B 38 48 8B 07 FF 90 38 01 00 00",
        " | ",
        "55 48 89 E5 41 55 49 89 FD 41 54 49 89 F4 53 48 8D 5D A0 48 89 DF 48 83 EC 48 \
        E8 ?? ?? ?? ?? 48 8D 05 ?? ?? ?? ?? 4C 89 E6 48 89 DF 48 89 45 A0 E8 ?? ?? ?? ?? \
        48 8B 05 ?? ?? ?? ?? 4D 89 E0 4C 89 E9 4C 89 E2 48 89 DE 0F 57 C0 48 8B 38 48 8B 07 \
        FF 90 38 01 00 00",
    );
    pub(crate) const PHYSENV_SIG: &str = concat!(
        "48 8B 3D ?? ?? ?? ?? 48 8D 95 ?? ?? ?? ?? 4C 89 E6 48 8B 07 FF 50 60",
        " | ",
        // x86-64 branch: `CreateFluidController(object, &fluidparams)` for the world water, right after
        // the callback flags get `| 0x200`; the variable is read directly (not through the GOT)
        "48 8B 3D ?? ?? ?? ?? 48 89 DE 48 8B 8D ?? ?? ?? ?? 48 8B 07 48 8D 91 08 02 00 00 FF 50 60",
    );
}

// ---- Linux glue (thin on purpose) -------------------------------------

pub(crate) mod lin {
    #[allow(clippy::wildcard_imports)]
    use super::*;

    /// Load address and full path of the loaded library whose path ends with one of
    /// `suffixes` (for example `/server_srv.so`).
    unsafe fn loaded_module(suffixes: &[&[u8]]) -> Option<(usize, CString)> {
        unsafe {
            struct Search<'a> {
                suffixes: &'a [&'a [u8]],
                found: Option<(usize, CString)>,
            }
            unsafe extern "C" fn find(
                info: *mut libc::dl_phdr_info,
                _size: usize,
                data: *mut c_void,
            ) -> c_int {
                unsafe {
                    let search = &mut *data.cast::<Search<'_>>();
                    let name = (*info).dlpi_name;
                    if name.is_null() {
                        return 0;
                    }
                    let name = CStr::from_ptr(name);
                    if search.suffixes.iter().any(|s| name.to_bytes().ends_with(s)) {
                        search.found = Some(((*info).dlpi_addr as usize, name.to_owned()));
                        return 1;
                    }
                    0
                }
            }
            let mut search = Search {
                suffixes,
                found: None,
            };
            libc::dl_iterate_phdr(Some(find), (&raw mut search).cast::<c_void>());
            search.found
        }
    }

    /// The address of a global variable that code reaches with `mov r64,[rip+x]` or
    /// `lea r64,[rip+x]` at `slot`.
    ///
    /// The x86-64 branch's modules are built so that these variables go through the GOT: the
    /// `mov` loads the variable's *address* from a slot the loader filled in (read-only after
    /// loading, so inside `PT_GNU_RELRO`). Other builds address the variable directly.
    pub(crate) unsafe fn resolve_global(slot: usize) -> usize {
        unsafe {
            unsafe extern "C" fn find(
                info: *mut libc::dl_phdr_info,
                _size: usize,
                data: *mut c_void,
            ) -> c_int {
                unsafe {
                    let slot = *data.cast::<usize>();
                    let info = &*info;
                    for i in 0..usize::from(info.dlpi_phnum) {
                        let ph = &*info.dlpi_phdr.add(i);
                        if ph.p_type == libc::PT_GNU_RELRO {
                            let start = info.dlpi_addr as usize + ph.p_vaddr as usize;
                            if (start..start + ph.p_memsz as usize).contains(&slot) {
                                return 1;
                            }
                        }
                    }
                    0
                }
            }
            let mut slot_in = slot;
            if libc::dl_iterate_phdr(Some(find), (&raw mut slot_in).cast::<c_void>()) == 1 {
                *(slot as *const usize)
            } else {
                slot
            }
        }
    }

    /// Load address of the 64-bit Linux server module (`server_srv.so`, `server.so`, or the game
    /// client's `server_client.so`).
    #[cfg(feature = "server")]
    pub(crate) unsafe fn server_base() -> *const u8 {
        unsafe {
            loaded_module(&[b"/server_srv.so", b"/server.so", b"/server_client.so"])
                .map_or(std::ptr::null(), |(base, _)| base as *const u8)
        }
    }

    /// Load address of the engine (`engine_srv.so` on a dedicated server, `engine.so`, or the
    /// game client's `engine_client.so`).
    pub(crate) unsafe fn engine_base() -> *const u8 {
        unsafe {
            loaded_module(&[b"/engine_srv.so", b"/engine.so", b"/engine_client.so"])
                .map_or(std::ptr::null(), |(base, _)| base as *const u8)
        }
    }

    /// The engine's export `name`, or null.
    pub(crate) unsafe fn engine_export(name: &CStr) -> *const c_void {
        unsafe {
            let Some((_, path)) =
                loaded_module(&[b"/engine_srv.so", b"/engine.so", b"/engine_client.so"])
            else {
                return std::ptr::null();
            };
            // Only asks for the library that is already loaded; it stays loaded after this.
            let engine = libc::dlopen(path.as_ptr(), libc::RTLD_LAZY | libc::RTLD_NOLOAD);
            if engine.is_null() {
                return std::ptr::null();
            }
            let export = libc::dlsym(engine, name.as_ptr());
            libc::dlclose(engine);
            export
        }
    }

    /// Load address of the 64-bit Linux client module (`client.so`, or `client_client.so` on the x86-64 branch).
    #[cfg(feature = "client")]
    pub(crate) unsafe fn client_base() -> *const u8 {
        unsafe {
            loaded_module(&[b"/client.so", b"/client_client.so"])
                .map_or(std::ptr::null(), |(base, _)| base as *const u8)
        }
    }

    /// True when this library was loaded as the client module (file name gmcl_*).
    #[cfg(all(feature = "server", feature = "client"))]
    pub(crate) unsafe fn is_client_module() -> bool {
        unsafe {
            let mut info: libc::Dl_info = std::mem::zeroed();
            if libc::dladdr(is_client_module as *const c_void, &raw mut info) == 0
                || info.dli_fname.is_null()
            {
                return false;
            }
            let path = CStr::from_ptr(info.dli_fname).to_bytes();
            let name = path.rsplit(|&c| c == b'/').next().unwrap_or(path);
            name.starts_with(b"gmcl_")
        }
    }
}

pub(crate) use lin as os;
