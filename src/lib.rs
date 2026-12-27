// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
//! `waterlevelercore` - per-entity water level overrides and fake water volumes for
//! Garry's Mod, as a server module (`gmsv_`) and a client module (`gmcl_`) built from this
//! one crate with the `server` and `client` features (see `Cargo.toml`). The volumes work on
//! the 64-bit Windows server and client and on the 64-bit Linux server and client.
//!
//! The server module registers the global table `waterlevelercore` (the `waterleveler` Lua
//! library in `addons/waterleveler/lua/includes/modules` wraps it and adds helpers) and methods
//! on the Entity metatable:
//!
//! ```lua
//! require("waterlevelercore")   -- raw module; the `waterleveler` Lua library wraps it
//! waterleveler.Set(ent, 3)        -- or ent:SetWaterLevelOverride(3)
//! waterleveler.Get(ent)           -- or ent:GetWaterLevelOverride()  -> number | nil
//! waterleveler.Clear(ent)         -- or ent:ClearWaterLevelOverride()
//! waterleveler.ClearAll()
//! waterleveler.IsHooked()         -- true if the engine hook is active
//! waterleveler.HookStatus()       -- human readable hook status
//! waterleveler.HookHits()         -- how many engine calls were overridden
//! waterleveler.SetSaveKey("m_nWaterLevel") -- datamap key written every tick; "" disables
//!
//! -- Water volumes (Windows x64 and Linux x64 server): world-space boxes the engine treats as water. The client
//! -- module has the volume functions, the counters, `SetDebug`, `TakeDebugLog` and `HookStatus`.
//! local id = waterleveler.AddVolume(x1, y1, z1, x2, y2, z2 [, "water" | "slime"])
//! waterleveler.RemoveVolume(id)
//! waterleveler.ClearVolumes()
//! waterleveler.VolumeCount()
//! waterleveler.PointInVolume(x, y, z)  -- pure lookup
//! waterleveler.BrushCount()            -- volume brushes in the engine's collision data
//! waterleveler.IsContentsHooked()
//! waterleveler.ContentsHits()          -- engine point queries answered with water
//! waterleveler.TraceHits()             -- traces rewritten as water-surface hits
//! waterleveler.BubbleClips()           -- server: bullet bubble trails clipped to a volume
//! waterleveler.ExplosionFixes()        -- server: explosives forced into water
//! waterleveler.ExplosionsRedirected()  -- server: explosion events sent as the water explosion
//! waterleveler.AttachFluid(physobj, nx, ny, nz, dist [, damping] [, options]) -- server: buoyancy
//! waterleveler.DetachFluid(id)
//! waterleveler.FluidCount()
//! waterleveler.SetDebug(1)             -- log what the hooks answer near a volume
//! waterleveler.TakeDebugLog()          -- ...and read (and empty) that log
//! ```
//!
//! Water volumes work by swapping vtable slots of the engine's `IEngineTrace` object:
//! slot 0 (`GetPointContents`) so points inside a box also report `CONTENTS_WATER`, and slot 4
//! (`TraceRay`) so rays and hulls that enter a box are stopped at it like at a water brush
//! (bullet splashes, ripples, explosions). No machine code is patched for those two.
//!
//! The water level overrides have three layers:
//!   1. Engine hook (64-bit `server.dll` or Linux `server_srv.so` only): `CBaseEntity::SetWaterLevel`
//!      is detoured, so the engine itself uses the override. That also keeps
//!      networking and `GM:OnEntityWaterLevelChanged` consistent.
//!   2. `Entity:WaterLevel()` is wrapped, so Lua always sees the override.
//!   3. Every server tick the override is also written into the entity's
//!      datamap via `Entity:SetSaveValue(key, level)`. This covers code paths
//!      that write the byte directly instead of calling `SetWaterLevel`, and
//!      is the only engine-side layer when the hook is not installed (its signature did
//!      not match this game build).
//!
//! Overrides are dropped automatically when the entity is removed.
//!
//! The Lua C API is resolved at runtime from the already-loaded `lua_shared`
//! library (dlsym / `GetProcAddress`), so there are no link-time dependencies.

#![allow(clippy::missing_safety_doc)]
// The unit tests need both modules (and Linux x86-64), so the test build of a one-feature
// configuration has none, and what only the tests use is unused there.
#![cfg_attr(
    all(test, not(all(feature = "server", feature = "client"))),
    allow(dead_code)
)]

#[cfg(not(any(feature = "server", feature = "client")))]
compile_error!("enable the `server` or the `client` feature");

// Crate-wide prelude: the std types the engine-ABI code in every file uses. Which of them a
// given build needs depends on the features and the platform, so unused ones are expected.
#[allow(unused_imports)]
pub(crate) use std::ffi::{c_char, c_int, c_void, CStr, CString};
#[allow(unused_imports)]
pub(crate) use std::sync::{Arc, Mutex};

/// `Mutex::lock` that carries on after a panic in another thread: the data is still usable,
/// and an engine callback must not panic because of it.
pub(crate) trait LockExt<T> {
    fn lock_unpoisoned(&self) -> std::sync::MutexGuard<'_, T>;
}

impl<T> LockExt<T> for Mutex<T> {
    fn lock_unpoisoned(&self) -> std::sync::MutexGuard<'_, T> {
        self.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[macro_use]
mod shared;
#[cfg(feature = "client")]
mod client;
#[cfg(feature = "server")]
mod server;
#[cfg(feature = "client")]
pub(crate) use client::*;
#[cfg(feature = "server")]
pub(crate) use server::*;
pub(crate) use shared::*;

#[cfg(not(all(target_arch = "x86_64", any(target_os = "linux", windows))))]
compile_error!("waterlevelercore supports x86-64 Windows and x86-64 Linux only");

// ---------------------------------------------------------------------------
// Engine hook: CBaseEntity::SetWaterLevel(int) (x86-64 only)
// ---------------------------------------------------------------------------
//
// Layout facts below were read out of the 64-bit Windows server.dll:
//   * SetWaterLevel(this = rcx, level = edx) is a non-virtual function with 18
//     direct call sites; its first 15 bytes are three position-independent
//     `mov [rsp+x], reg` instructions, so they can be relocated verbatim.
//   * m_nWaterLevel is a byte at this+0x2ab.
//   * The entity index is `*(i16*)(*(void**)(this + 0x30) + 6)` (m_pPev ->
//     m_EdictIndex); this is exactly what the Lua binding Entity:EntIndex does.

// ---------------------------------------------------------------------------
// Client realm (gmcl_waterlevelercore)
// ---------------------------------------------------------------------------
//
// Nothing about the water explosion is patched on the client: its effect finds the
// surface itself with a MASK_WATER trace up from the blast point and picks the
// underwater sound from that distance, so the client's hooked trace (see `shared/trace.rs`)
// is all it needs.

/// Set once the Lua API is loaded: `gmod13_close` must not touch it otherwise.
static LUA_LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Loads the Lua API: `gmod` finds the game's `lua_shared` itself. Its lookup panics when it
/// finds none; that is returned as an error instead.
unsafe fn load_lua_shared() -> Result<(), String> {
    std::panic::catch_unwind(|| unsafe { gmod::lua::load() })
        .map_err(|_| "lua_shared could not be found".to_string())
}

use std::sync::atomic::Ordering;

/// The module's entry point.
///
/// Written out instead of using `#[gmod::gmod13_open]` so that a `lua_shared` it cannot find is
/// reported and the module skipped, not a panic out of this `extern "C"` function, which aborts
/// the game.
#[no_mangle]
pub unsafe extern "C-unwind" fn gmod13_open(l: gmod::lua::State) -> i32 {
    unsafe {
        if let Err(why) = load_lua_shared() {
            eprintln!("[waterleveler] not loaded: {why}");
            return 0;
        }
        LUA_LOADED.store(true, Ordering::Release);
        gmod::lua::__set_state__internal(l);
        open_realm(l)
    }
}

// The body is a separate function: the `gmod` macro cannot parse `cfg` blocks or `c"..."` literals.
unsafe fn open_realm(l: gmod::lua::State) -> i32 {
    #[cfg(all(any(windows, target_os = "linux"), feature = "client"))]
    if unsafe { running_as_client() } {
        return unsafe { open_client(l) };
    }
    #[cfg(feature = "server")]
    {
        unsafe { open_server(l) }
    }
    #[cfg(not(feature = "server"))]
    {
        let _ = l;
        0
    }
}

/// Exported as `gmod13_close`: removes the hooks and Lua functions again.
#[gmod::gmod13_close]
pub unsafe fn gmod13_close(l: gmod::lua::State) -> i32 {
    unsafe { close_realm(l) }
}

// The body is a separate function: the `gmod` macro cannot parse `cfg` blocks or `c"..."` literals.
unsafe fn close_realm(l: gmod::lua::State) -> i32 {
    if !LUA_LOADED.load(Ordering::Acquire) {
        return 0;
    }
    #[cfg(all(any(windows, target_os = "linux"), feature = "client"))]
    if unsafe { running_as_client() } {
        return unsafe { close_client(l) };
    }
    #[cfg(feature = "server")]
    {
        unsafe { close_server(l) }
    }
    #[cfg(not(feature = "server"))]
    {
        let _ = l;
        0
    }
}

// ---------------------------------------------------------------------------
// Tests (Linux x86-64 host, both features): exercise the real hook machinery against the
// real code of the game's modules. Each test that needs a module skips itself when its path
// is not set: the 64-bit Windows modules in SERVER_DLL_X64 and CLIENT_DLL_X64, the Linux
// ones in SERVER_SO_X64 and CLIENT_SO_X64 (dev branch) and SERVER_SO_X86_64 and
// CLIENT_SO_X86_64 (x86-64 branch):
//   SERVER_DLL_X64=/path/to/server.dll SERVER_SO_X64=/path/to/server.so cargo test --release
// ---------------------------------------------------------------------------

#[cfg(all(test, target_os = "linux", feature = "server", feature = "client"))]
mod test;
