// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

/// client.dll: `C_BaseEntity::UpdateWaterState` loads the client's `enginetrace`
/// the same way (`mov rcx,[rip+disp32]`, `GetPointContents`, test `MASK_WATER`). The
/// pattern is only the load and the test, so it does not depend on the function's
/// frame.
pub(crate) const CLIENT_TRACE_SIG: &str =
    "48 8B 0D ?? ?? ?? ?? 48 8D 54 24 ?? 45 33 C0 48 8B 01 FF 10 A9 30 40 00 00";

/// client.dll: the start of `C_BasePlayer::CreateWaterEffects`, the function that spawns
/// the floating `effects/fleck_cement` specks (`splish` emitter) while `GetWaterLevel() >= 3`.
/// `cmp byte ptr [rcx+m_nWaterLevel], 3; mov rdi, rcx; jae <create>` falls through to
/// "set `m_bResampleWaterSurface`, return" when the level is lower; the match's last two bytes
/// are that `jae` (the number is the jump's length). The field offsets and the frame size are wildcards.
pub(crate) const FLECK_SIGS: &[(&str, usize)] = &[(
    "40 57 48 81 EC ?? ?? ?? ?? 80 B9 ?? ?? ?? ?? 03 48 8B F9 73 ??",
    2,
)];
