// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

/// client.dll: the start of `C_BasePlayer::CreateWaterEffects`, the function that spawns
/// the floating `effects/fleck_cement` specks (`splish` emitter) while `GetWaterLevel() >= 3`.
/// `cmp byte ptr [rcx+m_nWaterLevel], 3; mov rdi, rcx; jae <create>` falls through to
/// "set `m_bResampleWaterSurface`, return" when the level is lower; the match's last two bytes
/// are that `jae` The field offsets and the frame size are wildcards.
pub(crate) const FLECK_SIG: &str = "40 57 48 81 EC ?? ?? ?? ?? 80 B9 ?? ?? ?? ?? 03 48 8B F9 73 ??";
/// `CRendering3dView::PruneWorldListInfo`, from its start to its check of the draw flags.
pub(crate) const PRUNE_SIG: &str =
    "4C 8B DC 55 56 48 83 EC 38 8B B1 E8 00 00 00 48 8B E9 83 E6 30 83 FE 30 0F 84";
/// `FX_GunshotSplash`'s call of `FX_WaterRipple`, with its arguments.
pub(crate) const RIPPLE_SIG: &str = "4C 8D 45 ?? 41 0F 28 CC F3 44 0F 11 6C 24 20 ?? 8B CE E8";
