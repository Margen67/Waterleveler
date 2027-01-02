// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

//! What a signature match tells us about the code around it, read by decoding its
//! instructions with `iced-x86` instead of counting to a byte offset by hand. A game update
//! that shifts bytes inside a function then moves the offsets with it, and a match that is
//! not the code we expect fails with a reason instead of yielding a garbage address.
//!
//! The functions that interpret instructions take a slice of decoded instructions, so they
//! can be tested on hand-written bytes as well as on the real binaries.

use iced_x86::{Code, Decoder, DecoderOptions, FlowControl, Instruction, OpKind, Register};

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

/// Decodes `len` bytes of loaded code.
///
/// # Safety
/// They must be readable.
pub(crate) unsafe fn decode_at(at: *const u8, len: usize) -> Vec<Instruction> {
    decode_bytes(unsafe { std::slice::from_raw_parts(at, len) }, at as u64)
}

/// Whether the function only returns a global's value (`return te;`), directly or through a
/// pointer to the global: then it can be called without knowing more about it.
pub(crate) fn returns_global(code: &[Instruction]) -> bool {
    let Some(end) = code.iter().position(|i| i.code() == Code::Retnq) else {
        return false;
    };
    let mut loads = code[..end].iter().filter(|i| {
        let frame = matches!(i.code(), Code::Push_r64 | Code::Pop_r64)
            || i.code() == Code::Mov_rm64_r64 && i.op0_register() == Register::RBP;
        !frame
    });
    let from_rip =
        |i: &Instruction| i.op0_register() == Register::RAX && i.is_ip_rel_memory_operand();
    let through_rax = |i: &Instruction| {
        i.code() == Code::Mov_r64_rm64
            && i.op0_register() == Register::RAX
            && i.memory_base() == Register::RAX
            && i.memory_index() == Register::None
            && i.memory_displacement64() == 0
    };
    match (loads.next(), loads.next(), loads.next()) {
        (Some(load), None, _) => load.code() == Code::Mov_r64_rm64 && from_rip(load),
        (Some(load), Some(value), None) => {
            matches!(load.code(), Code::Lea_r64_m | Code::Mov_r64_rm64)
                && from_rip(load)
                && through_rax(value)
        }
        _ => false,
    }
}

/// Whether the function is `return i < 0 || i >= this->count ? nullptr : this->list[i]`, as
/// `IPhysics::GetActiveEnvironmentByIndex` is: it calls nothing, and compares its argument
/// with zero and a field before it reads an array of pointers.
pub(crate) fn indexes_a_list(code: &[Instruction]) -> bool {
    let (this, index) = if cfg!(any(windows, test)) {
        (Register::RCX, Register::EDX)
    } else {
        (Register::RDI, Register::ESI)
    };
    let end = code
        .iter()
        .position(|i| {
            matches!(
                i.flow_control(),
                FlowControl::Call
                    | FlowControl::IndirectCall
                    | FlowControl::UnconditionalBranch
                    | FlowControl::IndirectBranch
                    | FlowControl::Interrupt
            )
        })
        .unwrap_or(code.len());
    let code = &code[..end];
    let signed = code.iter().any(|i| {
        i.code() == Code::Test_rm32_r32 && i.op0_register() == index && i.op1_register() == index
    });
    let bounded = code.iter().any(|i| {
        i.code() == Code::Cmp_r32_rm32 && i.op0_register() == index && i.memory_base() == this
    });
    let indexed = code.iter().any(|i| {
        i.code() == Code::Mov_r64_rm64
            && i.op0_register() == Register::RAX
            && i.memory_index() == index.full_register()
            && i.memory_index_scale() == 8
    });
    signed && bounded && indexed
}

/// The offset in `return entity ? entity->field : nullptr`, as `IServerGameEnts::BaseEntityToEdict`
/// is: a check of the argument (in the register `entity`), one load from it, and nothing else but a frame.
#[cfg(any(feature = "server", test))]
pub(crate) fn edict_field(code: &[Instruction], entity: Register) -> Option<usize> {
    let end = code.iter().position(|i| i.code() == Code::Retnq)?;
    let mut body = code[..end].iter().filter(|i| {
        let frame = matches!(i.code(), Code::Push_r64 | Code::Pop_r64)
            || i.code() == Code::Mov_rm64_r64 && i.op0_register() == Register::RBP;
        !frame
    });
    let (Some(test), Some(null), Some(load), None) =
        (body.next(), body.next(), body.next(), body.next())
    else {
        return None;
    };
    // Null goes past the return, to where a zero is made.
    let zero = code
        .iter()
        .find(|i| i.ip() == null.near_branch_target())
        .is_some_and(|i| {
            matches!(i.code(), Code::Xor_r32_rm32 | Code::Xor_rm32_r32)
                && i.op0_register() == Register::EAX
                && i.op1_register() == Register::EAX
        });
    let known = test.code() == Code::Test_rm64_r64
        && test.op0_register() == entity
        && test.op1_register() == entity
        && null.code() == Code::Je_rel8_64
        && zero
        && load.code() == Code::Mov_r64_rm64
        && load.op0_register() == Register::RAX
        && load.memory_base() == entity
        && load.memory_index() == Register::None
        && !load.has_segment_prefix();
    usize::try_from(load.memory_displacement64())
        .ok()
        .filter(|at| known && (8..0x100).contains(at) && at.is_multiple_of(8))
}

/// From `IPhysicsFluidController::GetDensity`, whose whole body is `return this->attacher->density`:
/// the offset of the attacher in the controller, and that of the density in the attacher.
pub(crate) fn density_fields(code: &[Instruction]) -> Result<(usize, usize), &'static str> {
    const UNKNOWN: &str = "the fluid controller is not the expected one (different game build?)";
    let this = if cfg!(any(windows, test)) {
        Register::RCX
    } else {
        Register::RDI
    };
    let end = code
        .iter()
        .position(|i| i.code() == Code::Retnq)
        .ok_or(UNKNOWN)?;
    // Only these two touch anything but the frame pointer.
    let mut loads = code[..end]
        .iter()
        .filter(|i| i.op1_kind() == OpKind::Memory);
    let (Some(attacher), Some(density), None) = (loads.next(), loads.next(), loads.next()) else {
        return Err(UNKNOWN);
    };
    let plain = |i: &Instruction, base| {
        i.memory_base() == base && i.memory_index() == Register::None && !i.has_segment_prefix()
    };
    let known = attacher.code() == Code::Mov_r64_rm64
        && plain(attacher, this)
        && density.code() == Code::Movss_xmm_xmmm32
        && density.op0_register() == Register::XMM0
        && plain(density, attacher.op0_register());
    let offset = |i: &Instruction| {
        usize::try_from(i.memory_displacement64())
            .ok()
            .filter(|d| *d < 0x1000)
    };
    offset(attacher)
        .zip(offset(density))
        .filter(|_| known)
        .ok_or(UNKNOWN)
}

/// The address of the 6-byte `jae` in `if (0 >= this->density) return 0;`, with which vphysics'
/// buoyancy solver starts. `code` is from where the zero is made; after the jump the solver clears
/// its sums, which no other function that compares a field with zero does.
#[cfg(any(feature = "server", test))]
pub(crate) fn density_check(code: &[Instruction]) -> Option<usize> {
    let (zero, code) = code.split_first()?;
    let zeroed = matches!(zero.code(), Code::Xorps_xmm_xmmm128 | Code::Pxor_mm_mmm64)
        && zero.op0_register() == zero.op1_register();
    let compare = code
        .iter()
        .position(|i| i.code() == Code::Comiss_xmm_xmmm32)?;
    let (before, code) = code.split_at(compare);
    let (compare, code) = code.split_first()?;
    let this = compare.memory_base();
    let known = zeroed
        && before.iter().all(|i| i.op0_register() != Register::XMM0)
        && compare.op0_register() == Register::XMM0
        && compare.op1_kind() == OpKind::Memory
        && compare.memory_index() == Register::None;
    let jump = code
        .iter()
        .position(|i| i.flow_control() != FlowControl::Next)?;
    let cleared = code[jump + 1..]
        .iter()
        .take_while(|i| i.flow_control() == FlowControl::Next)
        .filter(|i| i.op0_kind() == OpKind::Memory && i.memory_base() == this)
        .count();
    let jump = &code[jump];
    (known && jump.code() == Code::Jae_rel32_64 && cleared > 4).then_some(jump.ip() as usize)
}

/// The displacement of a memory operand, if it is an offset into an entity or its vtable
/// rather than a stack slot or a small field.
fn entity_offset(i: &Instruction) -> Option<usize> {
    let base = i.memory_base();
    if matches!(base, Register::None | Register::RIP | Register::RSP) {
        return None;
    }
    usize::try_from(i.memory_displacement64() as i64)
        .ok()
        .filter(|d| (0x100..0x1000).contains(d))
}

/// Reads `CCollisionEvent::FluidEndTouch` from the `and [entity+m_iEFlags], ~EFL_TOUCHING_FLUID`
/// on. It ends in `entity->OnEntityEvent(ENTITY_EVENT_WATER_UNTOUCH, (void *)fluid->GetContents())`:
/// an indirect call, whose 32-bit result is widened to a pointer, and another one with 1 as
/// its first argument. Returns the offset of `m_iEFlags` and `OnEntityEvent`'s slot. Other
/// functions clear the flag too, so this also tells which one is it.
pub(crate) fn fluid_layout(code: &[Instruction]) -> Option<(usize, usize)> {
    const NOT_TOUCHING_FLUID: u32 = 0xFFF7_FFFF;
    let (clear, code) = code.split_first()?;
    if clear.code() != Code::And_rm32_imm32 || clear.immediate32() != NOT_TOUCHING_FLUID {
        return None;
    }
    let flags = entity_offset(clear)?;
    let end = code
        .iter()
        .position(|i| i.flow_control() == FlowControl::Return)
        .unwrap_or(code.len());
    let code = &code[..end];
    let is_call = |i: &Instruction| i.flow_control() == FlowControl::IndirectCall;
    let contents = code.iter().position(is_call)?;
    let event = contents + 1 + code[contents + 1..].iter().position(is_call)?;
    let between = &code[contents + 1..event];
    let widened = between.iter().any(|i| i.code() == Code::Movsxd_r64_rm32);
    let untouch = between
        .iter()
        .any(|i| i.code() == Code::Mov_r32_imm32 && i.immediate32() == 1);
    if !widened || !untouch {
        return None;
    }
    // MSVC calls through the vtable; GCC loads the function into a register before the first call.
    let call = &code[event];
    let load = if call.op0_kind() == OpKind::Memory {
        call
    } else {
        code[..contents]
            .iter()
            .rev()
            .find(|i| i.code() == Code::Mov_r64_rm64 && i.op0_register() == call.op0_register())?
    };
    let slot = entity_offset(load).filter(|d| d.is_multiple_of(8))? / 8;
    Some((flags, slot))
}

/// The offset of `m_iEFlags` in the `or [entity+m_iEFlags], EFL_TOUCHING_FLUID` that `code` starts
/// with.
pub(crate) fn touching_fluid_set(code: &[Instruction]) -> Option<usize> {
    let set = code.first()?;
    (set.code() == Code::Or_rm32_imm32 && set.immediate32() == 0x8_0000)
        .then(|| entity_offset(set))?
}

/// What `bubble_gate` found, as addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BubbleGate {
    /// The conditional jump after `cmp [gpGlobals->maxClients], 1`, its length, and whether it
    /// is taken for one player.
    pub(crate) jump: usize,
    pub(crate) jump_len: usize,
    pub(crate) taken: bool,
    /// The `call` of `UTIL_GetLocalPlayer`.
    pub(crate) call: usize,
    /// `CBaseEntity::m_nWaterLevel`.
    pub(crate) water_level: usize,
}

/// The conditional jump right after the `cmp` that `code` starts with: its address, length,
/// whether equality takes it, and where the code goes on if both sides are equal.
pub(crate) fn equal_branch(code: &[Instruction]) -> Option<(usize, usize, bool, usize)> {
    let jump = code.get(1)?;
    let taken = match jump.code() {
        Code::Je_rel8_64 | Code::Je_rel32_64 => true,
        Code::Jne_rel8_64 | Code::Jne_rel32_64 => false,
        _ => return None,
    };
    let equal = if taken {
        jump.near_branch_target()
    } else {
        jump.next_ip()
    };
    Some((jump.ip() as usize, jump.len(), taken, equal as usize))
}

/// Reads `maxClients == 1 && (player = UTIL_GetLocalPlayer()) && player->GetWaterLevel() == 3`
/// (`ShouldDrawUnderwaterBulletBubbles`, inlined or not) from its first comparison (`check`)
/// and the code that runs when that is true (`block`).
pub(crate) fn bubble_gate(check: &[Instruction], block: &[Instruction]) -> Option<BubbleGate> {
    let (jump, jump_len, taken, _) = equal_branch(check)?;
    // Zeroed arguments and maybe a frame, then the call.
    let call = block
        .iter()
        .position(|i| i.code() == Code::Call_rel32_64)
        .filter(|&at| at <= 4)?;
    let [test, no_player, level, ..] = block.get(call + 1..)? else {
        return None;
    };
    let known = test.code() == Code::Test_rm64_r64
        && test.op0_register() == Register::RAX
        && test.op1_register() == Register::RAX
        && matches!(no_player.code(), Code::Je_rel8_64 | Code::Je_rel32_64)
        && level.code() == Code::Cmp_rm8_imm8
        && level.memory_base() == Register::RAX
        && level.immediate8() == 3;
    // When both tests jump away, they go to the same place.
    let same_exit = taken || check[1].near_branch_target() == no_player.near_branch_target();
    (known && same_exit).then_some(BubbleGate {
        jump,
        jump_len,
        taken,
        call: block[call].ip() as usize,
        water_level: entity_offset(level)?,
    })
}
