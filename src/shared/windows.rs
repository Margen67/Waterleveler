// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

#[cfg(windows)]
pub(crate) mod win {
    /// Windows modules address their globals directly (`lea`/`mov` of the variable itself).
    #[cfg(feature = "server")]
    pub(crate) const fn resolve_global(address: usize) -> usize {
        address
    }

    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    /// The engine's export `name`, or null.
    pub(crate) unsafe fn engine_export(name: &std::ffi::CStr) -> *const std::ffi::c_void {
        unsafe {
            let engine = GetModuleHandleA(c"engine.dll".as_ptr().cast());
            if engine.is_null() {
                return std::ptr::null();
            }
            GetProcAddress(engine, name.as_ptr().cast())
                .map_or(std::ptr::null(), |f| f as *const std::ffi::c_void)
        }
    }

    #[cfg(feature = "server")]
    pub(crate) unsafe fn server_base() -> *const u8 {
        unsafe { GetModuleHandleA(c"server.dll".as_ptr().cast()) as *const u8 }
    }

    #[cfg(feature = "client")]
    pub(crate) unsafe fn client_base() -> *const u8 {
        unsafe { GetModuleHandleA(c"client.dll".as_ptr().cast()) as *const u8 }
    }
}

#[cfg(windows)]
pub(crate) use win as os;
