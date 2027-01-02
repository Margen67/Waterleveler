// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

mod fleck;
#[cfg(not(any(windows, test)))]
mod linux;
mod view;
#[cfg(any(windows, test))]
mod windows;

pub(crate) use fleck::*;
#[cfg(not(any(windows, test)))]
pub(crate) use linux::*;
pub(crate) use view::*;
#[cfg(any(windows, test))]
pub(crate) use windows::*;

use crate::shared::engine_brushes;
use crate::*;
use gmod::lua::State;
use std::sync::atomic::Ordering;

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

/// The client's call for the splash of a bullet, which it predicts, and the code that takes it to
/// `dispatch_effect`.
static SPLASH: Mutex<Option<(CodePatch, NearCode)>> = Mutex::new(None);

unsafe fn install_splash(client: *const u8) -> Result<(), &'static str> {
    unsafe {
        let (call, function) = find_splash(client, SPLASH_SIG)?;
        DISPATCH_EFFECT.store(function as usize, Ordering::Relaxed);
        let jump = near_jump(call, dispatch_effect as *const ())?;
        let patch = jump.redirect(call)?;
        patch.write(true)?;
        *SPLASH.lock_unpoisoned() = Some((patch, jump));
        Ok(())
    }
}

/// `waterlevelercore.IsSide(x, y, z)`: whether something that hit a volume there hit a side, which has no
/// splashes.
#[gmod::lua_function]
unsafe fn l_is_side(l: State) -> i32 {
    unsafe {
        let p = [1, 2, 3].map(|i| l.to_number(i) as f32);
        l.push_boolean(VOLUMES.lock_unpoisoned().is_side(p));
        1
    }
}

unsafe fn remove_splash() {
    let splash = SPLASH.lock_unpoisoned().take();
    if let Some((patch, _)) = splash {
        let _ = unsafe { patch.write(false) };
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
/// volumes (`AddVolume` etc.), which it makes into brushes so the client sees and hears
/// them like the server does.
#[cfg(all(any(windows, target_os = "linux"), feature = "client"))]
pub(crate) unsafe fn open_client(l: State) -> i32 {
    unsafe {
        let base = l.get_top();
        {
            // Nothing goes in until the Lua side says this client has collision data of
            // its own (`SetBrushes`).
            let report = match engine_brushes::open(c"EngineTraceClient003") {
                Ok(()) => Report::success("engine brushes"),
                Err(why) => Report::error(format!("volumes are not engine brushes: {why}")),
            };
            let status = format!("client: {}", report.text);
            // Errors always print; the all-good status only with `developer` above 0.
            log(l, report.level, &format!("[waterleveler] {status}"));
            *HOOK_STATUS.lock_unpoisoned() = status;
            let warn = |what: &str, why: &str| {
                let text = format!("[waterleveler] {what}: {why}");
                log(l, LogLevel::Warning, &text);
            };
            // The specks underwater: an optional patch, the rest works without it.
            if let Err(why) = install_fleck_patch(os::module_base(os::CLIENT)) {
                warn("fleck option unavailable", why);
            }
            if let Err(why) = interface!(CLIENT, c"GameMovement001")
                .and_then(|m| install_currents(os::module_base(os::CLIENT), m))
            {
                warn("currents are not predicted for players", why);
            }
            if let Err(why) = interface!(ENGINE, c"VEngineRenderView014")
                .and_then(|view| install_view(os::module_base(os::CLIENT), view))
            {
                warn("volumes cannot be drawn as the game's own water", why);
            }
            if let Err(why) = install_splash(os::module_base(os::CLIENT)) {
                warn("sides of volumes splash like their surface", why);
            }
            set_library(
                l,
                &[
                    (c"SetFlecks", l_set_flecks),
                    (c"SetBrushes", l_set_brushes),
                    (c"SetVolumeWater", l_set_volume_water),
                    (c"SetWaterFog", l_set_water_fog),
                    (c"SetMainView", l_set_main_view),
                    (c"SetApart", l_set_apart),
                    (c"ViewWater", l_view_water),
                    (c"IsSide", l_is_side),
                ],
            );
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
        remove_currents();
        remove_view();
        remove_splash();
        volumes().clear();
        engine_brushes::close();
        l.push_nil();
        l.set_global(c"waterlevelercore".as_ptr());
        l.set_top(base);
        0
    }
}
