// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::*;
use std::sync::atomic::{AtomicU64, AtomicUsize};

pub(crate) static TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);

pub(crate) static HITS: AtomicU64 = AtomicU64::new(0);

/// Walks the executable sections of a loaded PE image (`base` = module
/// base) and returns the single match of [`SIG`].
pub(crate) unsafe fn scan_image(base: *const u8) -> Result<*mut u8, &'static str> {
    unsafe { scan_sig(base, SIG) }
}
