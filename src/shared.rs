// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// Code shared by the server and the client module.

#[cfg(feature = "server")]
#[macro_use]
mod abi;
pub(crate) mod brush;
pub(crate) mod collision;
#[cfg(feature = "server")]
mod decode;
mod detours;
pub(crate) mod engine_brushes;
#[cfg(feature = "server")]
pub(crate) mod hook_state;
mod hull;
mod image;
#[cfg(target_os = "linux")]
mod linux;
mod lua_api;
mod memory;
#[cfg(all(feature = "server", feature = "client"))]
mod realm;
mod scan;
mod state;
mod water;
#[cfg(windows)]
mod windows;

#[cfg(feature = "server")]
pub(crate) use abi::vfn;
#[cfg(feature = "server")]
pub(crate) use decode::*;
pub(crate) use detours::*;
pub(crate) use hull::*;
pub(crate) use image::*;
#[cfg(target_os = "linux")]
pub(crate) use linux::*;
pub(crate) use lua_api::*;
pub(crate) use memory::*;
#[cfg(all(feature = "server", feature = "client"))]
pub(crate) use realm::*;
pub(crate) use scan::*;
pub(crate) use state::*;
pub(crate) use water::*;
#[cfg(windows)]
pub(crate) use windows::*;
