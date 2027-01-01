// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use region::{Allocation, Protection};

/// Makes the range writable and returns the protection it had before (as `Protection` bits).
unsafe fn make_writable(p: *mut u8, n: usize) -> Option<u32> {
    unsafe {
        let old = region::query(p).ok()?.protection();
        region::protect(p, n, old | Protection::WRITE).ok()?;
        Some(old.bits() as u32)
    }
}

unsafe fn restore_protect(p: *mut u8, n: usize, old: u32) {
    unsafe {
        let _ = region::protect(p, n, Protection::from_bits_retain(old as usize));
    }
}

/// Code of ours that a `call` in a game module can reach. One call is redirected there: the
/// function it called stays as it is for everyone else.
#[allow(missing_debug_implementations)]
pub(crate) struct NearCode(Allocation);

// Nothing changes the memory after it is made.
#[allow(clippy::non_send_fields_in_send_ty)]
unsafe impl Send for NearCode {}

impl NearCode {
    /// The patch that sends the 5-byte `call` at `at` here.
    pub(crate) unsafe fn redirect(&self, at: *const u8) -> Result<CodePatch, &'static str> {
        let offset = i32::try_from(self.0.as_ptr::<u8>() as isize - (at as isize + 5))
            .map_err(|_| "the code is too far away to call")?;
        Ok(unsafe { CodePatch::new(at.add(1), offset.to_le_bytes().to_vec()) })
    }
}

/// Copies `code` into new executable memory within reach of `from`.
pub(crate) unsafe fn near_code(from: *const u8, code: &[u8]) -> Result<NearCode, &'static str> {
    const STEP: usize = 1 << 20;
    const REACH: usize = 1 << 30;
    let addresses =
        (1..REACH / STEP).flat_map(|i| [from.wrapping_sub(i * STEP), from.wrapping_add(i * STEP)]);
    for address in addresses {
        // Taken addresses fail on Windows and give memory elsewhere on Linux.
        let Ok(mut memory) = region::alloc_at(address, code.len(), Protection::READ_WRITE) else {
            continue;
        };
        if memory.as_ptr::<u8>().addr().abs_diff(from.addr()) < REACH {
            unsafe {
                std::ptr::copy_nonoverlapping(code.as_ptr(), memory.as_mut_ptr(), code.len());
                region::protect(memory.as_ptr::<u8>(), code.len(), Protection::READ_EXECUTE)
                    .map_err(|_| "could not make memory executable")?;
            }
            return Ok(NearCode(memory));
        }
    }
    Err("no free memory near the code to patch")
}

/// Near code that jumps to `function`.
#[cfg(feature = "client")]
pub(crate) unsafe fn near_jump(
    from: *const u8,
    function: *const (),
) -> Result<NearCode, &'static str> {
    // jmp [rip+0], then the address
    let mut code = vec![0xFF, 0x25, 0, 0, 0, 0];
    code.extend_from_slice(&(function as u64).to_le_bytes());
    unsafe { near_code(from, &code) }
}

/// How code memory is made writable; a test swaps in its own.
pub(crate) struct Platform {
    /// Returns the old protection, or `None` if the memory cannot be made writable.
    pub(crate) make_writable: unsafe fn(*mut u8, usize) -> Option<u32>,
    pub(crate) restore_protect: unsafe fn(*mut u8, usize, u32),
}

/// Bytes of the engine's code and what to put there instead.
#[derive(Debug)]
pub(crate) struct CodePatch {
    at: usize,
    original: Vec<u8>,
    patched: Vec<u8>,
}

impl CodePatch {
    /// # Safety
    /// `at` must be readable for as many bytes as `patched` has.
    pub(crate) unsafe fn new(at: *const u8, patched: Vec<u8>) -> Self {
        let original = unsafe { std::slice::from_raw_parts(at, patched.len()) }.to_vec();
        Self {
            at: at as usize,
            original,
            patched,
        }
    }

    pub(crate) unsafe fn write(&self, on: bool) -> Result<(), &'static str> {
        let bytes = if on { &self.patched } else { &self.original };
        let p = self.at as *mut u8;
        unsafe {
            let Some(old) = (PLATFORM.make_writable)(p, bytes.len()) else {
                return Err("could not make the game's code writable");
            };
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            (PLATFORM.restore_protect)(p, bytes.len(), old);
        }
        Ok(())
    }
}

pub(crate) const PLATFORM: Platform = Platform {
    make_writable,
    restore_protect,
};
