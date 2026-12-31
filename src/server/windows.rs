// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::*;
use std::sync::atomic::Ordering;

pub(crate) const OFF_PEV: usize = 0x30;

pub(crate) const OFF_EDICT_INDEX: usize = 6;

/// Entity index of a `CBaseEntity`: Windows reads the edict (`pev`, then the edict's
/// index); Linux reads the entity's own `CBaseHandle` (`m_RefEHandle`, at +8: the vtable
/// is at +0), whose low 14 bits are the index into the entity list.
pub(crate) unsafe fn entity_index(this: *const u8) -> Option<i32> {
    unsafe {
        let pev = *this.add(OFF_PEV).cast::<*const u8>();
        if pev.is_null() {
            None
        } else {
            Some(i32::from(*pev.add(OFF_EDICT_INDEX).cast::<i16>()))
        }
    }
}

/// Signature of `CBaseEntity::SetWaterLevel`. `??` bytes are the vtable displacement of the
/// `NetworkStateChanged` call and the offset of `m_nWaterLevel`, which differs between
/// game builds.
pub(crate) const SIG: &str = "48 89 5C 24 08 48 89 6C 24 10 48 89 74 24 18 57 \
                       48 83 EC 20 8B FA 0F B6 A9 ?? ?? 00 00 48 8B F1 \
                       38 91 ?? ?? 00 00 74 17 48 8B 01 48 8D 91 ?? ?? \
                       00 00 FF 90 ?? ?? 00 00 40 88 BE ?? ?? 00 00";

// ---- Fluid controllers (buoyancy) --------------------------------------
//
// How a map's water brush becomes buoyant, read from the 64-bit server.dll
// (world setup) and vphysics.dll:
//   obj = physenv->CreatePolyObjectStatic(collide, <water material>, ...)   // slot 8
//   physenv->CreateFluidController(obj, &fluidparams_t)                     // slot 11
// CreateFluidController (vphysics) takes the fluid's density from
// the object's *surface-property material* (so the object must use
// "water"), reads the surface plane (WORLD space, normal pointing out of
// the fluid), current velocity, damping (+0x1c), game data (+0x28) and
// contents (+0x34), and makes the object a trigger. Props that overlap it
// then get buoyancy and drag from vphysics. DestroyFluidController is
// slot 12 (SDK order; slots 8 and 11 were both confirmed).

/// Finds `mov rcx,[physenv]; lea r8,[..]; mov rdx,rsi; mov r9,[rcx];
/// call [r9+0x58]` in the world-setup code. The rip displacement of the
/// first instruction is the `physenv` global.
pub(crate) const PHYSENV_SIG: &str =
    "48 8B 0D ?? ?? ?? ?? 4C 8D 85 ?? ?? ?? ?? 48 8B D6 4C 8B 09 41 FF 51 58";

pub(crate) const CREATE_FLUID_SLOT: usize = 11;

pub(crate) const DESTROY_FLUID_SLOT: usize = 12;

/// `IPhysicsObject` vtable slots (confirmed in the world water setup:
/// `call [rbx+0xb8]`, `or ax,0x200`, `call [rbx+0xb0]`).
pub(crate) const OBJ_SET_CALLBACK_FLAGS_SLOT: usize = 0xb0 / 8;

pub(crate) const OBJ_GET_CALLBACK_FLAGS_SLOT: usize = 0xb8 / 8;

// ---- CCollisionEvent::FluidEndTouch(IPhysicsObject *, IPhysicsFluidController *) --
//
// A physics object remembers the fluids it is touching, and when it is
// destroyed vphysics calls FluidEndTouch for each of them, even for a
// fluid controller that was destroyed in the meantime (our DetachFluid).
// The splash code in there reads the dead controller and crashed the
// game: removing a water volume (or the prop in it) while a prop was
// inside. The hook recognises the controllers this module destroyed and
// does the rest of FluidEndTouch without them: it clears
// EFL_TOUCHING_FLUID and sends ENTITY_EVENT_WATER_UNTOUCH, no splash.
// (The signature covers the entity offsets and slots used here.)

pub(crate) const FLUID_END_TOUCH_SIG: &str = "48 89 5C 24 10 48 89 7C 24 18 41 56 48 83 EC 20 \
    FF 81 ?? ?? 00 00 4D 8B F0 48 8B DA 48 8B F9 48 85 D2 0F 84 ?? ?? ?? ?? 4D 85 C0 74 ?? \
    48 8B 02 48 8B CA 48 89 74 24 30 FF 90 88 00 00 00 48 8B F0 48 85 C0 74 ?? \
    48 8B D0 48 8B CF E8 ?? ?? ?? ?? 0F 2F 05 ?? ?? ?? ?? 72 ?? 4C 8B C6 48 8B D3 49 8B CE \
    E8 ?? ?? ?? ?? 81 A6 ?? ?? 00 00 FF FF F7 FF 49 8B CE 49 8B 06 48 8B 1E FF 50 30 \
    4C 63 C0 BA 01 00 00 00 48 8B CE FF 93 ?? ?? 00 00 FF 8F ?? ?? 00 00";

/// `IPhysicsObject::GetGameData` (the entity), vtable offset 0x88.
pub(crate) const OBJ_GET_GAME_DATA_SLOT: usize = 0x88 / 8;

/// `CBaseEntity::m_iEFlags` and its `EFL_TOUCHING_FLUID` bit.
pub(crate) const ENTITY_EFLAGS_OFFSET: usize = 0x190;

/// `CBaseEntity::OnEntityEvent(event`, data), vtable offset 0x2e8.
pub(crate) const ENTITY_EVENT_SLOT: usize = 0x2e8 / 8;

// ---- UTIL_BubbleTrail(const Vector &from, const Vector &to, int count) --
//
// Found in the 64-bit server.dll by signature (5 call sites; it is the
// only user of the bubble sprite index that takes a from/to pair). It asks
// for the water height above both end points with a downward MASK_WATER
// ray (the ray helper), clips the trail by that *depth* only, and
// sends the whole remaining segment to clients as one temp entity with
// `count` bubbles. Nothing limits the trail sideways, so a shot that
// leaves a volume through a side wall produces a trail as long as the
// bullet's flight. In a map the pool walls do that job; a volume has none.
//
// The hook clips the segment to the volume it is in (or enters) first and
// scales `count` by the kept fraction; everything else is left alone.

pub(crate) const BUBBLE_TRAIL_SIG: &str =
    "48 8B C4 48 89 58 08 48 89 70 10 57 48 81 EC E0 00 00 00 \
                                    F3 0F 10 49 08 41 8B F0 0F 29 70 E8 0F 28 D1 \
                                    F3 0F 58 15 ?? ?? ?? ?? 0F 29 78 D8 48 8B FA \
                                    44 0F 29 48 B8 48 8B D9 E8";

// ---- Multiplayer effects (see `effects.rs`) ----------------------------

/// The two inlined underwater-bubble checks, `gpGlobals->maxClients == 1 &&
/// (player = UTIL_GetLocalPlayer()) && player->GetWaterLevel() == 3`: in `FireBullets`
/// (short jumps) and in `HandleShotImpactingWater` (near jumps).
pub(crate) const WATER_GATE_SIGS: [&str; 2] = [
    "48 8B 05 ?? ?? ?? ?? 83 78 1C 01 75 ?? 33 D2 33 C9 E8 ?? ?? ?? ?? 48 85 C0 74 ?? \
     80 B8 ?? ?? 00 00 03",
    "48 8B 05 ?? ?? ?? ?? 83 78 1C 01 0F 85 ?? ?? ?? ?? 33 D2 33 C9 E8 ?? ?? ?? ?? \
     48 85 C0 0F 84 ?? ?? ?? ?? 80 B8 ?? ?? 00 00 03",
];

/// `CBaseEntity::FireBullets`' prologue.
pub(crate) const FIRE_BULLETS_SIG: &str = concat!(
    "48 89 4C 24 08 55 53 56 57 41 54 41 56 41 57 \
    48 8D AC 24 ?? ?? ?? ?? 48 81 EC ?? ?? ?? ?? 0F 10 02 45 33 E4 48 8B F1",
    " | ",
    // x86-64 branch: with a stack cookie
    "40 55 53 56 57 41 54 41 56 41 57 48 8D AC 24 ?? ?? ?? ?? 48 81 EC ?? ?? ?? ?? \
    44 0F 29 94 24 ?? ?? ?? ?? 48 8B 05 ?? ?? ?? ?? 48 33 C4 48 89 85 ?? ?? ?? ?? \
    0F 10 02 45 33 E4 48 8B F1",
);

/// `DispatchEffect`, through its `te->DispatchEffect` call; the last global it loads is `te`.
pub(crate) const DISPATCH_EFFECT_SIG: &str = "48 89 5C 24 08 57 48 83 EC 70 48 8B D9 48 8B FA \
    48 8D 4C 24 30 E8 ?? ?? ?? ?? 48 8D 05 ?? ?? ?? ?? 48 8B D7 48 8D 4C 24 30 \
    48 89 44 24 30 E8 ?? ?? ?? ?? 48 8B 0D ?? ?? ?? ?? 48 8D 54 24 30 48 89 7C 24 28 \
    4C 8B CF 0F 57 D2 48 89 5C 24 20 48 8B 01 FF 90 30 01 00 00";

/// Reads `m_iEFlags`' offset and the `OnEntityEvent` vtable slot out of a match of
/// `FLUID_END_TOUCH_SIG`.
pub(crate) unsafe fn learn_fluid_layout(at: *const u8) -> Result<(), &'static str> {
    unsafe {
        let (flags, event_slot) = fluid_layout(&decode_match(at, FLUID_END_TOUCH_SIG))?;
        EFLAGS_OFFSET.store(flags, Ordering::SeqCst);
        EVENT_SLOT.store(event_slot, Ordering::SeqCst);
        Ok(())
    }
}
