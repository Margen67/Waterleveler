// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

mod fleck;
#[cfg(not(any(windows, test)))]
mod linux;
mod trace;
#[cfg(any(windows, test))]
mod windows;

pub(crate) use fleck::*;
#[cfg(not(any(windows, test)))]
pub(crate) use linux::*;
pub(crate) use trace::*;
#[cfg(any(windows, test))]
pub(crate) use windows::*;

use crate::shared::engine_brushes;
use crate::*;
use gmod::lua::State;

/// `waterlevelercore.SetBrushes(bool)`: whether this client's volumes are added to the
/// engine. Not for a listen server's host, whose collision data the server's module fills.
#[cfg(all(any(windows, target_os = "linux"), feature = "client"))]
#[gmod::lua_function]
unsafe fn l_set_brushes(l: State) -> i32 {
    unsafe {
        engine_brushes::enable(l.get_boolean(1));
        0
    }
}

/// True when this DLL is the client module. With both features built in that is decided
/// from the file name (gmcl_*); a build with only one feature has no choice to make.
#[cfg(all(any(windows, target_os = "linux"), feature = "client"))]
#[cfg_attr(not(feature = "server"), allow(clippy::missing_const_for_fn))] // only const without the name check
pub(crate) unsafe fn running_as_client() -> bool {
    #[cfg(feature = "server")]
    unsafe {
        is_client_module()
    }
    #[cfg(not(feature = "server"))]
    true
}

/// Loaded as `gmcl_waterlevelercore`: the client's water. The Lua side gives it the
/// volumes (`AddVolume` etc.); its engine trace is
/// patched so the client sees and hears them like the server does.
#[cfg(all(any(windows, target_os = "linux"), feature = "client"))]
pub(crate) unsafe fn open_client(l: State) -> i32 {
    unsafe {
        let base = l.get_top();
        {
            // Nothing goes in until the Lua side says this client has collision data of
            // its own (`SetBrushes`). Without the engine's data the trace hooks serve.
            let brushes = engine_brushes::open();
            let report = match hook_state::install_client_contents() {
                Ok(report) => report,
                Err(why) => Report::error(format!("trace hook failed: {why}")),
            };
            let status = format!("client: {}", report.text);
            // Errors and warnings always print; the all-good status only with `developer` above 0.
            log(l, report.level, &format!("[waterleveler] {status}"));
            *HOOK_STATUS.lock_unpoisoned() = status;
            if let Err(why) = brushes {
                log(
                    l,
                    LogLevel::Warning,
                    &format!("[waterleveler] volumes are not engine brushes: {why}"),
                );
            }
            // The specks underwater: an optional patch, the rest works without it.
            if let Err(why) = install_fleck_patch(os::client_base()) {
                log(
                    l,
                    LogLevel::Warning,
                    &format!("[waterleveler] fleck option unavailable: {why}"),
                );
            }
            l.create_table(0, 10);
            let t = base + 1;
            set_fn(l, t, c"AddVolume", l_add_volume);
            set_fn(l, t, c"RemoveVolume", l_remove_volume);
            set_fn(l, t, c"SetVolumeActive", l_set_volume_active);
            set_fn(l, t, c"AddHull", l_add_hull);
            set_fn(l, t, c"AddHullGroup", l_add_hull_group);
            set_fn(l, t, c"GroupFaces", l_group_faces);
            set_fn(l, t, c"HullFaces", l_hull_faces);
            set_fn(l, t, c"ClearVolumes", l_clear_volumes);
            set_fn(l, t, c"BeginBatch", l_begin_batch);
            set_fn(l, t, c"EndBatch", l_end_batch);
            set_fn(l, t, c"VolumeCount", l_volume_count);
            set_fn(l, t, c"PointInVolume", l_point_in_volume);
            set_fn(l, t, c"IsContentsHooked", l_is_contents_hooked);
            set_fn(l, t, c"ContentsHits", l_contents_hits);
            set_fn(l, t, c"TraceHits", l_trace_hits);
            set_fn(l, t, c"SetFlecks", l_set_flecks);
            set_fn(l, t, c"SetBrushes", l_set_brushes);
            set_fn(l, t, c"BrushCount", l_brush_count);
            set_fn(l, t, c"SetDebug", l_set_debug);
            set_fn(l, t, c"TakeDebugLog", l_take_debug_log);
            set_fn(l, t, c"HookStatus", l_hook_status);
            l.set_global(c"waterlevelercore".as_ptr());
            l.set_top(base);
            0
        }
    }
}

#[cfg(all(any(windows, target_os = "linux"), feature = "client"))]
pub(crate) unsafe fn close_client(l: State) -> i32 {
    unsafe {
        let base = l.get_top();
        remove_fleck_patch();
        hook_state::uninstall_contents();
        CLIENT_ENTITY_LIST.store(0, Ordering::SeqCst);
        volumes().clear();
        engine_brushes::close();
        l.push_nil();
        l.set_global(c"waterlevelercore".as_ptr());
        l.set_top(base);
        0
    }
}
