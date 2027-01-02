// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

// ---- Fluid controllers (buoyancy) --------------------------------------
//
// How a map's water brush becomes buoyant, read from the 64-bit server.dll
// (world setup) and vphysics.dll:
//   obj = physenv->CreatePolyObjectStatic(collide, <water material>, ...)   // slot 8
//   physenv->CreateFluidController(obj, &fluidparams_t)                     // slot 11
// CreateFluidController (vphysics) reads the surface plane (WORLD space, normal
// pointing out of the fluid), current velocity, damping (+0x1c), game data (+0x28)
// and contents (+0x34), and makes the object a trigger. It takes the density from the
// object's surface material and ignores the rest of the parameters; `tune_fluid`
// sets those in the controller afterwards. Props that overlap it
// then get buoyancy and drag from vphysics. DestroyFluidController is
// slot 12 (SDK order; slots 8 and 11 were both confirmed).

pub(crate) const CREATE_FLUID_SLOT: usize = 11;

pub(crate) const DESTROY_FLUID_SLOT: usize = 12;

/// `IServerGameEnts::BaseEntityToEdict`, and the register its entity is in.
pub(crate) const BASE_ENTITY_TO_EDICT_SLOT: usize = 4;

pub(crate) const ENTITY_ARGUMENT: iced_x86::Register = iced_x86::Register::RDX;

/// `IPhysicsEnvironment::GetObjectList`.
pub(crate) const GET_OBJECT_LIST_SLOT: usize = 47;

/// `IServerTools::GetTempEntsSystem`.
pub(crate) const GET_TEMP_ENTS_SLOT: usize = 32;

/// `IPhysicsFluidController::GetDensity`.
pub(crate) const GET_DENSITY_SLOT: usize = 4;

/// `IPhysicsObject::IsStatic`.
pub(crate) const OBJ_IS_STATIC_SLOT: usize = 1;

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

/// `IPhysicsObject::GetGameData` (the entity), vtable offset 0x88.
pub(crate) const OBJ_GET_GAME_DATA_SLOT: usize = 0x88 / 8;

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

/// `CBaseEntity::FireBullets(const FireBulletsInfo_t &)`: copying the bullets' description at
/// its start (`movups xmm0, [rdx]; xor r12d, r12d; mov rsi, rcx`).
pub(crate) const FIRE_BULLETS_SIG: &str = "0F 10 02 45 33 E4 48 8B F1";
