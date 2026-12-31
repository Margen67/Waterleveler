// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use super::*;

/// A signature's bytes (the first alternative) with every wildcard set to zero, ready to patch.
fn bytes_of(sig: &str) -> Vec<u8> {
    parse_sig(alternatives(sig).next().unwrap())
        .iter()
        .map(|b| b.unwrap_or(0))
        .collect()
}

fn put(bytes: &mut [u8], at: usize, value: &[u8]) {
    bytes[at..at + value.len()].copy_from_slice(value);
}

#[test]
pub(crate) fn a_global_is_the_rip_relative_load_in_the_match() {
    // mov rcx,[rip+0x100]
    let one = decode_bytes(&[0x48, 0x8B, 0x0D, 0x00, 0x01, 0x00, 0x00, 0x90], 0x1000);
    assert_eq!(only_global(&one), Ok(0x1000 + 7 + 0x100));
    // ... then lea rdx,[rip+0x10]: two loads are one too many
    let two = decode_bytes(
        &[
            0x48, 0x8B, 0x0D, 0x00, 0x01, 0x00, 0x00, // mov rcx,[rip+0x100]
            0x48, 0x8D, 0x15, 0x10, 0x00, 0x00, 0x00, // lea rdx,[rip+0x10]
        ],
        0x1000,
    );
    assert!(only_global(&two).is_err());
    // no load at all, or only one that is not of a global (a comparison)
    let none = decode_bytes(&[0x90, 0x48, 0x89, 0xD8], 0x1000);
    assert!(only_global(&none).is_err());
    // comiss xmm0,[rip+0x10] is a read of a constant, not a global load
    let constant = decode_bytes(&[0x0F, 0x2F, 0x05, 0x10, 0x00, 0x00, 0x00], 0x1000);
    assert!(only_global(&constant).is_err());
}

#[test]
pub(crate) fn decoding_stops_at_a_cut_instruction() {
    // a complete nop, then the first two bytes of a mov rcx,[rip+disp32]
    let code = decode_bytes(&[0x90, 0x48, 0x8B], 0x1000);
    assert_eq!(code.len(), 1);
}

#[test]
pub(crate) fn fluid_layout_reads_the_flags_offset_and_the_event_slot() {
    let mut code = bytes_of(FLUID_END_TOUCH_SIG);
    put(&mut code, 106, &[0x98, 0x01]); // and [rsi+0x198], ~EFL_TOUCHING_FLUID
    put(&mut code, 139, &[0xE8, 0x02]); // call [rbx+0x2e8]
    assert_eq!(
        fluid_layout(&decode_bytes(&code, 0x1000)),
        Ok((0x198, 0x2e8 / 8))
    );
    // a call that is not at a slot boundary is not a vtable call
    let mut odd = code.clone();
    put(&mut odd, 139, &[0xE9, 0x02]);
    assert!(fluid_layout(&decode_bytes(&odd, 0x1000)).is_err());
    assert!(fluid_layout(&[]).is_err());
}

#[test]
pub(crate) fn linux_fluid_layout_reads_the_flag_and_the_loaded_event_slot() {
    // and dword [r13+0x1c0],0xfff7ffff; mov r12,[rax+0x2f0]; call [rax+0x38]; call r12
    let code: &[u8] = &[
        0x41, 0x81, 0xA5, 0xC0, 0x01, 0x00, 0x00, 0xFF, 0xFF, 0xF7, 0xFF, 0x4C, 0x8B, 0xA0, 0xF0,
        0x02, 0x00, 0x00, 0xFF, 0x50, 0x38, 0x41, 0xFF, 0xD4,
    ];
    assert_eq!(
        fluid_layout_via_load(&decode_bytes(code, 0x1000)),
        Ok((0x1c0, 0x2f0 / 8))
    );
    // no flag clear, no layout
    assert!(fluid_layout_via_load(&decode_bytes(&code[11..], 0x1000)).is_err());
    assert!(fluid_layout_via_load(&[]).is_err());
}

// ---- The decoder against the real binaries -------------------------------------------
//
// Before the decoder, each of these was read at a byte position counted by hand. Those
// positions are kept here, only as the reference to compare with.

unsafe fn legacy_rip(at: *const u8, disp_at: usize) -> usize {
    unsafe {
        let disp = at.add(disp_at).cast::<i32>().read_unaligned() as isize;
        at.offset(disp_at as isize + 4 + disp) as usize
    }
}

const unsafe fn legacy_u32(at: *const u8, i: usize) -> usize {
    unsafe { at.add(i).cast::<u32>().read_unaligned() as usize }
}

#[test]
pub(crate) fn decoded_windows_server_lookups_match_the_counted_offsets() {
    let Some(d) = server_dll() else {
        eprintln!("SERVER_DLL_X64 not set; skipping");
        return;
    };
    let pe = parse_pe(&d);
    let img = map_image(&d, &pe);
    unsafe {
        let base = img.as_ptr();
        let env = scan_sig(base, PHYSENV_SIG).unwrap();
        assert_eq!(
            only_global(&decode_match(env, PHYSENV_SIG)),
            Ok(legacy_rip(env, 3))
        );
        let end_touch = scan_sig(base, FLUID_END_TOUCH_SIG).unwrap();
        assert_eq!(
            fluid_layout(&decode_match(end_touch, FLUID_END_TOUCH_SIG)),
            Ok((legacy_u32(end_touch, 106), legacy_u32(end_touch, 139) / 8))
        );
    }
}

#[test]
pub(crate) fn decoded_linux_lookups_match_the_counted_offsets() {
    for build in &BUILDS {
        let Some(server) = build.server() else {
            eprintln!("{}: files not set; skipping", build.name);
            continue;
        };
        unsafe {
            let base = map_elf(&server);
            let env = scan_sig(base, linux_sigs::PHYSENV_SIG).unwrap();
            assert_eq!(
                only_global(&decode_match(env, linux_sigs::PHYSENV_SIG)),
                Ok(legacy_rip(env, 3))
            );
            let end_touch = scan_sig(base, linux_sigs::FLUID_END_TOUCH_SIG).unwrap();
            // The `and dword ptr [reg+disp32], ~EFL_TOUCHING_FLUID` itself, found by its immediate.
            let body = std::slice::from_raw_parts(end_touch, 256);
            let mask = find_sig(body, "FF FF F7 FF")[0];
            assert_eq!(
                fluid_layout_via_load(&decode_match(end_touch, linux_sigs::FLUID_END_TOUCH_SIG)),
                Ok((legacy_u32(end_touch, mask - 4), 0x2f0 / 8)),
                "{}",
                build.name
            );
        }
    }
}
