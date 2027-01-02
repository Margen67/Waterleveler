// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::*;

/// `CRendering3dView::PruneWorldListInfo` (see `linux_sigs::PRUNE_SIG`).
pub(crate) const PRUNE_SIG: &str = linux_sigs::PRUNE_SIG;
/// `C_BasePlayer::CreateWaterEffects`' water level check (see `linux_sigs::FLECK_SIG`).
pub(crate) const FLECK_SIG: &str = linux_sigs::FLECK_SIG;
/// `FX_GunshotSplash`'s call for the ring (see `linux_sigs::RIPPLE_SIG`).
pub(crate) const RIPPLE_SIG: &str = linux_sigs::RIPPLE_SIG;
