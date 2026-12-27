// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

/// client.dll: the start of `C_BasePlayer::CreateWaterEffects`, the function that spawns
/// the floating `effects/fleck_cement` specks (`splish` emitter) while `GetWaterLevel() >= 3`.
/// `cmp byte ptr [rcx+m_nWaterLevel], 3; mov rdi, rcx; jae <create>` falls through to
/// "set `m_bResampleWaterSurface`, return" when the level is lower; the match's last two bytes
/// are that `jae` (the number is the jump's length). The field offsets and the frame size are wildcards.
pub(crate) const FLECK_SIGS: &[(&str, usize)] = &[(
    "40 57 48 81 EC ?? ?? ?? ?? 80 B9 ?? ?? ?? ?? 03 48 8B F9 73 ??",
    2,
)];
