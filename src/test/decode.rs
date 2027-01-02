// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use super::*;
use iced_x86::Register;

fn decode(hex: &str) -> Vec<iced_x86::Instruction> {
    let bytes: Vec<u8> = parse_sig(hex).into_iter().flatten().collect();
    decode_bytes(&bytes, 0x1000)
}

#[test]
pub(crate) fn decoding_stops_at_a_cut_instruction() {
    // a complete nop, then the first two bytes of a mov rcx,[rip+disp32]
    assert_eq!(decode("90 48 8B").len(), 1);
}

#[test]
pub(crate) fn a_getter_of_a_global_is_recognised() {
    for getter in [
        "48 8B 05 E1 D8 67 00 C3",                         // Windows
        "48 8D 05 E1 07 DB 00 48 8B 00 C3",                // Linux, dev branch
        "48 8B 05 29 B4 E0 00 55 48 89 E5 5D 48 8B 00 C3", // Linux, x86-64 branch
    ] {
        assert!(returns_global(&decode(getter)), "{getter}");
    }
    for other in [
        "48 8D 05 E1 07 DB 00 C3",                // the address of an object
        "48 8B 41 08 C3",                         // a field
        "48 8B 05 E1 D8 67 00 48 8B 40 08 C3",    // a field of a global
        "E8 00 00 00 00 48 8B 05 E1 D8 67 00 C3", // does something first
        "48 8B 05 E1 D8 67 00",                   // does not return here
    ] {
        assert!(!returns_global(&decode(other)), "{other}");
    }
}

#[test]
pub(crate) fn the_environment_lookup_is_recognised() {
    // Windows, dev and x86-64 branch
    for lookup in [
        "85 D2 78 10 3B 51 20 7D 0B 48 8B 41 10 8B D2 48 8B 04 D0 C3 33 C0 C3",
        "85 D2 78 11 3B 51 18 7D 0C 48 8B 41 08 48 63 D2 48 8B 04 D0 C3 33 C0 C3",
    ] {
        assert!(indexes_a_list(&decode(lookup)), "{lookup}");
    }
    // The functions in the other branch's slot: a jump elsewhere, and one that calls.
    for other in [
        "48 8B CA 49 8B D0 E9 75 63 FF FF CC 85 D2 78 10 3B 51 20 7D 0B 48 8B 41 10 8B D2 48 8B 04 D0 C3",
        "40 53 48 83 EC 20 48 8B D9 48 8B 49 50 48 85 C9 74 24 8B D2 E8 F7 D1 06 00 85 C0 7E 19",
    ] {
        assert!(!indexes_a_list(&decode(other)), "{other}");
    }
}

/// `BaseEntityToEdict` of Windows (both branches), Linux (dev) and Linux (x86-64), the register of
/// its entity and the offset in it.
pub(crate) const EDICT_LOOKUPS: [(&str, Register, usize); 3] = [
    (
        "48 85 D2 74 05 48 8B 42 30 C3 33 C0 C3",
        Register::RDX,
        0x30,
    ),
    (
        "48 85 F6 74 0B 48 8B 46 40 C3 66 0F 1F 44 00 00 31 C0 C3",
        Register::RSI,
        0x40,
    ),
    (
        "55 48 85 F6 48 89 E5 74 07 48 8B 46 40 5D C3 90 31 C0 5D C3",
        Register::RSI,
        0x40,
    ),
];

/// The function is in the module as it is in the list above.
pub(crate) fn edict_lookup_is_in(image: &[u8], code: &str) {
    assert!(!find_all(image, &parse_sig(code)).is_empty(), "{code}");
}

#[test]
fn the_edict_is_found_only_in_a_plain_lookup() {
    for (code, entity, field) in EDICT_LOOKUPS {
        assert_eq!(edict_field(&decode(code), entity), Some(field), "{code}");
        let other = [Register::RDX, Register::RSI][usize::from(entity == Register::RDX)];
        assert_eq!(edict_field(&decode(code), other), None, "{code}");
    }
    for code in [
        "48 8B 42 30 C3",                                        // no check
        "48 85 D2 74 05 48 8B 42 30",                            // no return
        "48 85 D2 75 05 48 8B 42 30 C3 33 C0 C3",                // the check the other way round
        "48 85 D2 74 05 48 8B 41 30 C3 33 C0 C3",                // another object's field
        "48 85 D2 74 05 48 8D 42 30 C3 33 C0 C3",                // an address
        "48 85 D2 74 05 48 8B 42 33 C3 33 C0 C3",                // not aligned
        "48 85 D2 74 05 48 8B 42 F8 C3 33 C0 C3",                // before the object
        "48 85 D2 74 05 48 8B 42 30 C3 48 89 D0 C3",             // null gives something else
        "48 85 D2 74 09 48 8B 42 30 48 8B 40 08 C3 33 C0 C3",    // a field of what is there
        "48 85 D2 74 0A E8 00 00 00 00 48 8B 42 30 C3 33 C0 C3", // does something first
        "E9 00 00 00 00 CC CC",
    ] {
        assert_eq!(edict_field(&decode(code), Register::RDX), None, "{code}");
    }
}

/// `FluidEndTouch` from the flag on, as each compiler writes it.
const END_TOUCH: [(&str, (usize, usize)); 3] = [
    // Windows
    (
        "81 A6 98 01 00 00 FF FF F7 FF 49 8B CE 49 8B 06 48 8B 1E FF 50 30 4C 63 C0 \
        BA 01 00 00 00 48 8B CE FF 93 E8 02 00 00",
        (0x198, 0x2e8 / 8),
    ),
    // Linux, dev branch
    (
        "81 A5 C0 01 00 00 FF FF F7 FF 4C 8B A0 F0 02 00 00 49 8B 06 FF 50 38 48 63 D0 \
        BE 01 00 00 00 4C 89 EF 41 FF D4",
        (0x1c0, 0x2f0 / 8),
    ),
    // Linux, x86-64 branch
    (
        "81 A6 C0 01 00 00 FF FF F7 FF 4C 89 EF 49 8B 06 4C 8B A0 F0 02 00 00 49 8B 45 00 \
        FF 50 38 48 63 D0 BE 01 00 00 00 4C 89 F7 41 FF D4",
        (0x1c0, 0x2f0 / 8),
    ),
];

#[test]
pub(crate) fn fluid_layout_reads_the_flags_offset_and_the_event_slot() {
    for (code, layout) in END_TOUCH {
        assert_eq!(fluid_layout(&decode(code)), Some(layout));
        for (from, to) in [
            ("BE 01", "BE 02"), // another event
            ("BA 01", "BA 02"),
            ("63 ", "89 "),     // the contents are not widened
            ("F0 02", "F1 02"), // not a vtable slot
            ("E8 02", "E9 02"),
            ("F7 FF", "F6 FF"), // another flag
            ("FF 50", "8B 50"), // no call for the contents
        ] {
            let broken = code.replacen(from, to, 1);
            assert!(
                broken == code || fluid_layout(&decode(&broken)).is_none(),
                "{broken}"
            );
        }
    }
    // Another function that clears the flag and returns, before something with the right shape.
    let returns = format!("81 A3 AC 04 00 00 FF FF F7 FF C3 {}", &END_TOUCH[0].0[30..]);
    assert!(fluid_layout(&decode(&returns)).is_none());
    assert!(fluid_layout(&[]).is_none());
}

#[test]
pub(crate) fn bubble_checks_are_read_in_every_form() {
    let gate = |check: &str, block: &str| bubble_gate(&decode(check), &decode(block));
    let compare = "83 78 1C 01";
    // `jne` over it, short and near, to where `je` goes: the block follows the 6 or 10 bytes. It is
    // decoded at the same address here, so the jumps' targets are given for that.
    let short = gate(
        &format!("{compare} 75 20"),
        "33 D2 33 C9 E8 FF F7 19 00 48 85 C0 74 18 80 B8 B3 02 00 00 03",
    )
    .expect("short jumps");
    assert_eq!(
        (short.jump, short.jump_len, short.taken),
        (0x1004, 2, false)
    );
    assert_eq!((short.call, short.water_level), (0x1004, 0x2b3));
    assert_eq!(always_equal(&short), [0x90; 2]);
    let near = gate(
        &format!("{compare} 0F 85 20 00 00 00"),
        "33 D2 33 C9 E8 2C C2 19 00 48 85 C0 0F 84 18 00 00 00 80 B8 B3 02 00 00 03",
    )
    .expect("near jumps");
    assert_eq!(always_equal(&near), [0x90; 6]);
    // `je` to it, with and without a frame
    let framed = gate(
        &format!("{compare} 74 08"),
        "55 31 F6 31 FF 48 89 E5 E8 0B 7E 98 00 48 85 C0 74 16 80 B8 DB 02 00 00 03",
    )
    .expect("a function");
    assert_eq!(always_equal(&framed), [0xEB]);
    let far = gate(
        &format!("{compare} 0F 84 08 00 00 00"),
        "31 F6 31 FF E8 5F 7A 98 00 48 85 C0 0F 84 57 FF FF FF 80 B8 DB 02 00 00 03",
    )
    .expect("out of line");
    assert_eq!(always_equal(&far), [0x90, 0xE9]);
    for (check, block) in [
        // the two tests go to different places
        (
            "83 78 1C 01 75 21",
            "33 D2 33 C9 E8 FF F7 19 00 48 85 C0 74 18 80 B8 B3 02 00 00 03",
        ),
        // not a test for equality
        (
            "83 78 1C 01 7F 08",
            "31 F6 31 FF E8 5F 7A 98 00 48 85 C0 74 18 80 B8 DB 02 00 00 03",
        ),
        // another water level, or none
        (
            "83 78 1C 01 74 08",
            "31 F6 31 FF E8 5F 7A 98 00 48 85 C0 74 18 80 B8 DB 02 00 00 02",
        ),
        (
            "83 78 1C 01 74 08",
            "31 F6 31 FF E8 5F 7A 98 00 48 85 C0 74 18 C3",
        ),
    ] {
        assert!(gate(check, block).is_none(), "{check} / {block}");
    }
}
