// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use std::ffi::{c_int, c_void, CStr, CString};

/// The 64-bit Linux server's and client's signatures. Always compiled (the tests check them
/// against the real `server.so` and `client.so`), used only by the Linux build.
#[cfg(any(feature = "server", feature = "client"))]
#[allow(dead_code)]
pub(crate) mod linux_sigs {
    /// `client.so`: `C_BasePlayer::CreateWaterEffects`' `GetWaterLevel() < 3` check, up to and
    /// including the conditional jump. The dev branch compares the byte itself (`cmp byte ptr
    /// [rdi+disp32], 2; jbe early_return`); the x86-64 branch loads it first (`movzx eax, byte
    /// ptr [rdi+disp32]; cmp eax, 2; jg create`).
    pub(crate) const FLECK_SIG: &str = "48 83 EC ?? 80 BF ?? ?? ?? ?? 02 0F 86 ?? ?? ?? ?? \
        | 48 83 EC ?? 0F B6 87 ?? ?? ?? ?? 83 F8 02 7F ??";
    /// `client.so`: `CRendering3dView::PruneWorldListInfo`, from its start to its check of the draw
    /// flags: the dev branch, then the x86-64 one.
    pub(crate) const PRUNE_SIG: &str =
        "55 48 89 E5 41 57 41 56 41 55 41 54 53 48 83 EC 08 44 8B B7 E8 00 00 00 \
        45 89 F7 41 83 E7 30 41 83 FF 30 0F 84 \
        | 55 48 89 E5 41 56 41 55 49 89 FD 41 54 53 44 8B B7 E8 00 00 00 \
        45 89 F4 41 83 E4 30 41 83 FC 30 0F 84";
    /// `CBaseEntity::HandleShotImpactingWater` in both modules, up to its call for the splash: the dev
    /// branch, then the client and the server of the x86-64 one.
    pub(crate) const SPLASH_SIG: &str =
        "F3 0F 11 85 ?? ?? ?? ?? 0F 85 ?? ?? 00 00 48 8D 3D ?? ?? ?? ?? 4C 89 F6 E8 \
        | 83 8D ?? ?? ?? ?? 01 4C 89 F6 48 8D 3D ?? ?? ?? ?? E8 \
        | 83 8D ?? ?? ?? ?? 01 48 89 DE 48 8D 3D ?? ?? ?? ?? E8";
    /// `UTIL_BubbleTrail`. The four wildcards in a row are two instructions in either order.
    pub(crate) const BUBBLE_TRAIL_SIG: &str =
        "55 48 89 E5 41 57 41 56 41 ?? ?? ?? ?? 41 54 49 89 F4 53 48 89 FB 48 83 EC 68 \
        F3 0F 10 47 08 F3 0F 10 0D ?? ?? ?? ?? F3 0F 58 C8 E8 ?? ?? ?? ?? \
        F3 0F 10 0D ?? ?? ?? ?? 4C 89 E7 0F 28 D0 F3 41 0F 10 44 24 08 F3 0F 5C 53 08";
    /// `CBaseEntity::FireBullets(const FireBulletsInfo_t &)`: copying the bullets' description
    /// at its start, 8 bytes at a time.
    pub(crate) const FIRE_BULLETS_SIG: &str = "48 8B 06 48 89 85 ?? ?? ?? ?? \
        48 8B 46 08 48 89 85 ?? ?? ?? ?? 48 8B 46 10 48 89 85 ?? ?? ?? ?? \
        48 8B 46 18 48 89 85 ?? ?? ?? ?? 48 8B 46 20";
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

    /// The engine: `engine_srv.so` on a dedicated server, `engine.so`, or the game client's
    /// `engine_client.so`.
    pub(crate) const ENGINE: &[&[u8]] = &[b"/engine_srv.so", b"/engine.so", b"/engine_client.so"];
    /// The server module: `server_srv.so`, `server.so`, or the game client's `server_client.so`.
    #[cfg(feature = "server")]
    pub(crate) const SERVER: &[&[u8]] = &[b"/server_srv.so", b"/server.so", b"/server_client.so"];
    #[cfg(feature = "server")]
    pub(crate) const VPHYSICS: &[&[u8]] =
        &[b"/vphysics_srv.so", b"/vphysics.so", b"/vphysics_client.so"];
    /// The client module: `client.so`, or `client_client.so` on the x86-64 branch.
    #[cfg(feature = "client")]
    pub(crate) const CLIENT: &[&[u8]] = &[b"/client.so", b"/client_client.so"];

    /// Load address of `module` (one of the lists above), or null.
    pub(crate) unsafe fn module_base(module: &[&[u8]]) -> *const u8 {
        unsafe { loaded_module(module) }.map_or(std::ptr::null(), |(base, _)| base as *const u8)
    }

    /// The export `name` of `module`, or null.
    pub(crate) unsafe fn module_export(module: &[&[u8]], name: &CStr) -> *const c_void {
        unsafe {
            let Some((_, path)) = loaded_module(module) else {
                return std::ptr::null();
            };
            // Only asks for the library that is already loaded; it stays loaded after this.
            let library = libc::dlopen(path.as_ptr(), libc::RTLD_LAZY | libc::RTLD_NOLOAD);
            if library.is_null() {
                return std::ptr::null();
            }
            let export = libc::dlsym(library, name.as_ptr());
            libc::dlclose(library);
            export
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
