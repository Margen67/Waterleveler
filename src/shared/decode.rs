// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

//! What a signature match tells us about the code around it, read by decoding its
//! instructions with `iced-x86` instead of counting to a byte offset by hand. A game update
//! that shifts bytes inside a function then moves the offsets with it, and a match that is
//! not the code we expect fails with a reason instead of yielding a garbage address.
//!
//! The functions that interpret instructions take a slice of decoded instructions, so they
//! can be tested on hand-written bytes as well as on the real binaries.

#[cfg(any(windows, test, target_os = "linux"))]
use crate::{alternatives, parse_sig};
use iced_x86::Register;
use iced_x86::{Code, Decoder, DecoderOptions, Instruction};

/// Decodes `bytes` as x86-64 starting at address `ip`, so RIP-relative operands resolve to
/// real addresses. Stops at the first undecodable instruction (a signature may end in the
/// middle of one).
pub(crate) fn decode_bytes(bytes: &[u8], ip: u64) -> Vec<Instruction> {
    let mut decoder = Decoder::with_ip(64, bytes, ip, DecoderOptions::NONE);
    let mut out = Vec::new();
    while decoder.can_decode() {
        let instruction = decoder.decode();
        if instruction.is_invalid() {
            break;
        }
        out.push(instruction);
    }
    out
}

/// Decodes the bytes `sig` matched at `at`. Every instruction in the match begins at a
/// boundary, because all signatures start at one.
///
/// # Safety
/// `at` must be the start of a match of `sig`, so that its bytes are readable.
pub(crate) unsafe fn decode_match(at: *const u8, sig: &str) -> Vec<Instruction> {
    // The alternative that matches here (a game build has one); the bytes are compared one
    // at a time so a mismatch stops before the end of a longer alternative.
    let len = alternatives(sig)
        .find_map(|alt| {
            let pat = parse_sig(alt);
            // SAFETY: only bytes up to the first mismatch are read, and a match is readable.
            pat.iter()
                .enumerate()
                .all(|(i, b)| b.is_none_or(|b| b == unsafe { *at.add(i) }))
                .then_some(pat.len())
        })
        // (callers pass real matches; the first alternative's length otherwise)
        .unwrap_or_else(|| parse_sig(alternatives(sig).next().unwrap()).len());
    // SAFETY: the match covers `len` bytes of the image.
    let bytes = unsafe { std::slice::from_raw_parts(at, len) };
    decode_bytes(bytes, at as u64)
}

/// Addresses loaded with `mov r64,[rip+x]` or `lea r64,[rip+x]`: the engine's globals.
fn global_loads(code: &[Instruction]) -> impl Iterator<Item = usize> + '_ {
    code.iter()
        .filter(|i| {
            matches!(i.code(), Code::Mov_r64_rm64 | Code::Lea_r64_m) && i.is_ip_rel_memory_operand()
        })
        .map(|i| i.ip_rel_memory_address() as usize)
}

/// The global that the match's only RIP-relative load refers to.
#[cfg(feature = "server")]
pub(crate) fn only_global(code: &[Instruction]) -> Result<usize, &'static str> {
    let mut loads = global_loads(code);
    match (loads.next(), loads.next()) {
        (Some(global), None) => Ok(global),
        (None, _) => Err("the matched code does not load a global"),
        _ => Err("the matched code loads more than one global"),
    }
}

/// The global that the match's last RIP-relative load refers to.
#[cfg(feature = "server")]
pub(crate) fn last_global(code: &[Instruction]) -> Result<usize, &'static str> {
    global_loads(code)
        .last()
        .ok_or("the matched code does not load a global")
}

/// The displacement of a memory operand addressed off a general register (not RIP or RSP),
/// if it is an offset into a game object rather than a stack slot or a small field.
#[cfg(all(feature = "server", any(windows, test, target_os = "linux")))]
fn object_field(i: &Instruction) -> Option<usize> {
    let base = i.memory_base();
    if matches!(base, Register::None | Register::RIP | Register::RSP) {
        return None;
    }
    let disp = i.memory_displacement64() as i64;
    usize::try_from(disp)
        .ok()
        .filter(|d| (0x100..0x1000).contains(d))
}

#[cfg(all(feature = "server", any(windows, test, target_os = "linux")))]
const LAYOUT_ERROR: &str = "the entity layout is not the expected one (different game build?)";

/// `m_iEFlags`' offset in `CCollisionEvent::FluidEndTouch`: the `and [entity+x],
/// ~EFL_TOUCHING_FLUID`.
#[cfg(all(feature = "server", any(windows, test, target_os = "linux")))]
fn fluid_flags(code: &[Instruction]) -> Option<(usize, usize)> {
    const NOT_TOUCHING_FLUID: u32 = 0xFFF7_FFFF;
    let at = code
        .iter()
        .position(|i| i.code() == Code::And_rm32_imm32 && i.immediate32() == NOT_TOUCHING_FLUID)?;
    object_field(&code[at]).map(|flags| (at, flags))
}

/// A vtable displacement, as a slot (the displacement is a multiple of 8, and is the
/// engine's own entity vtable, which is large).
#[cfg(all(feature = "server", any(windows, test, target_os = "linux")))]
fn entity_slot(i: &Instruction) -> Option<usize> {
    usize::try_from(i.memory_displacement64() as i64)
        .ok()
        .filter(|d| d.is_multiple_of(8) && (0x100..0x1000).contains(d))
        .map(|d| d / 8)
}

/// From the Windows `CCollisionEvent::FluidEndTouch`: `m_iEFlags`' offset and the
/// `OnEntityEvent` vtable slot (the last indirect call).
#[cfg(all(feature = "server", any(windows, test)))]
pub(crate) fn fluid_layout(code: &[Instruction]) -> Result<(usize, usize), &'static str> {
    let (_, flags) = fluid_flags(code).ok_or(LAYOUT_ERROR)?;
    let event = code
        .iter()
        .rev()
        .find(|i| i.code() == Code::Call_rm64 && i.memory_base() != Register::None)
        .and_then(entity_slot)
        .ok_or(LAYOUT_ERROR)?;
    Ok((flags, event))
}

/// From the Linux `CCollisionEvent::FluidEndTouch`: `m_iEFlags`' offset and the
/// `OnEntityEvent` vtable slot. GCC loads the function pointer into a register
/// (`mov r12,[rax+x]`, then `call r12` after the arguments are set up), so the slot is the
/// first load from a plausible vtable displacement after the flag is cleared (the vtable
/// pointer's own load, `mov rax,[r14]`, comes first in some builds).
#[cfg(all(feature = "server", target_os = "linux"))]
pub(crate) fn fluid_layout_via_load(code: &[Instruction]) -> Result<(usize, usize), &'static str> {
    let (at, flags) = fluid_flags(code).ok_or(LAYOUT_ERROR)?;
    let event = code[at..]
        .iter()
        .filter(|i| i.code() == Code::Mov_r64_rm64 && i.memory_base() != Register::None)
        .find_map(entity_slot)
        .ok_or(LAYOUT_ERROR)?;
    Ok((flags, event))
}
