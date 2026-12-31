// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

#[cfg(windows)]
pub(crate) mod win {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    pub(crate) const ENGINE: &std::ffi::CStr = c"engine.dll";
    #[cfg(feature = "server")]
    pub(crate) const SERVER: &std::ffi::CStr = c"server.dll";
    #[cfg(feature = "server")]
    pub(crate) const VPHYSICS: &std::ffi::CStr = c"vphysics.dll";
    #[cfg(feature = "client")]
    pub(crate) const CLIENT: &std::ffi::CStr = c"client.dll";

    /// Load address of `module` (one of the names above), or null.
    pub(crate) unsafe fn module_base(module: &std::ffi::CStr) -> *const u8 {
        unsafe { GetModuleHandleA(module.as_ptr().cast()) as *const u8 }
    }

    /// The export `name` of `module`, or null.
    pub(crate) unsafe fn module_export(
        module: &std::ffi::CStr,
        name: &std::ffi::CStr,
    ) -> *const std::ffi::c_void {
        unsafe {
            let module = GetModuleHandleA(module.as_ptr().cast());
            if module.is_null() {
                return std::ptr::null();
            }
            GetProcAddress(module, name.as_ptr().cast())
                .map_or(std::ptr::null(), |f| f as *const std::ffi::c_void)
        }
    }
}

#[cfg(windows)]
pub(crate) use win as os;
