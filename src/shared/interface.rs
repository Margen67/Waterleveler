// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::*;

/// The interface `name` of a loaded engine module (`os::ENGINE` and so on), from the
/// `CreateInterface` every one of them exports.
macro_rules! interface {
    ($module:ident, $name:expr) => {
        $crate::shared::create_interface(
            $crate::os::module_export($crate::os::$module, c"CreateInterface"),
            $name,
        )
    };
}
pub(crate) use interface;

/// # Safety
/// `create` must be a module's `CreateInterface`, or null.
pub(crate) unsafe fn create_interface(
    create: *const c_void,
    name: &CStr,
) -> Result<*mut c_void, &'static str> {
    type CreateInterface = unsafe extern "C" fn(*const c_char, *mut c_int) -> *mut c_void;
    if create.is_null() {
        return Err("CreateInterface was not found");
    }
    let found = unsafe {
        let create: CreateInterface = std::mem::transmute(create);
        create(name.as_ptr(), std::ptr::null_mut())
    };
    if found.is_null() {
        return Err("the game has no interface of this version");
    }
    Ok(found)
}
