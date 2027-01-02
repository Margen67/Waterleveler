// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// Code shared by the server and the client module.

#[cfg(feature = "server")]
#[macro_use]
mod abi;
pub(crate) mod brush;
pub(crate) mod collision;
// The client reads only one address from the code.
#[cfg_attr(not(feature = "server"), allow(dead_code))]
mod decode;
#[cfg(feature = "server")]
mod detours;
pub(crate) mod engine_brushes;
#[cfg(feature = "server")]
pub(crate) mod hook_state;
mod hull;
mod image;
mod interface;
#[cfg(target_os = "linux")]
mod linux;
mod lua_api;
mod memory;
mod movement;
#[cfg(all(feature = "server", feature = "client"))]
mod realm;
mod scan;
mod splash;
mod state;
mod water;
#[cfg(windows)]
mod windows;

#[cfg(feature = "server")]
pub(crate) use abi::vfn;
pub(crate) use decode::*;
#[cfg(feature = "server")]
pub(crate) use detours::*;
pub(crate) use hull::*;
pub(crate) use image::*;
pub(crate) use interface::*;
#[cfg(target_os = "linux")]
pub(crate) use linux::*;
pub(crate) use lua_api::*;
pub(crate) use memory::*;
pub(crate) use movement::*;
#[cfg(all(feature = "server", feature = "client"))]
pub(crate) use realm::*;
pub(crate) use scan::*;
pub(crate) use splash::*;
pub(crate) use state::*;
pub(crate) use water::*;
#[cfg(windows)]
pub(crate) use windows::*;
