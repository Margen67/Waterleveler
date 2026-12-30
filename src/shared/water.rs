// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

//! Whether a point is in water, as the engine sees it (`IEngineTrace::GetPointContents`):
//! the map's water, water brush entities and this module's volumes alike.

use crate::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The engine's `IEngineTrace`, or 0.
pub(crate) static ENGINE_TRACE: AtomicUsize = AtomicUsize::new(0);

/// `CONTENTS_SLIME | CONTENTS_WATER`
const MASK_WATER: c_int = 0x30;

/// Gets the engine's trace interface by its name (`EngineTraceServer003` or
/// `EngineTraceClient003`) from the engine's exported `CreateInterface`.
pub(crate) unsafe fn open_engine_trace(name: &CStr) -> Result<(), &'static str> {
    unsafe {
        type CreateInterface = unsafe extern "C" fn(*const c_char, *mut c_int) -> *mut c_void;
        let create = os::engine_export(c"CreateInterface");
        if create.is_null() {
            return Err("the engine's CreateInterface was not found");
        }
        let create: CreateInterface = std::mem::transmute(create);
        let trace = create(name.as_ptr(), std::ptr::null_mut());
        if trace.is_null() {
            return Err("the engine has no trace interface of this version");
        }
        ENGINE_TRACE.store(trace as usize, Ordering::Relaxed);
        Ok(())
    }
}

/// A test for water at a point, if the trace interface was found.
pub(crate) fn water_test() -> Option<impl Fn([f32; 3]) -> bool> {
    let trace = ENGINE_TRACE.load(Ordering::Relaxed) as *mut c_void;
    (!trace.is_null()).then_some(move |point: [f32; 3]| unsafe {
        // Slot 0: `int GetPointContents(const Vector &, IHandleEntity **)`.
        type GetPointContents =
            unsafe extern "C" fn(*mut c_void, *const f32, *mut *mut c_void) -> c_int;
        let get = trace.cast::<*const GetPointContents>().read().read();
        get(trace, point.as_ptr(), std::ptr::null_mut()) & MASK_WATER != 0
    })
}
