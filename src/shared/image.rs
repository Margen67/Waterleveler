// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

#[cfg(feature = "server")]
use object::elf::PT_GNU_EH_FRAME;
use object::elf::{FileHeader64, EM_X86_64, PF_X, PT_LOAD};
#[cfg(feature = "server")]
use object::pe::IMAGE_DIRECTORY_ENTRY_EXCEPTION;
use object::pe::{ImageDosHeader, ImageNtHeaders64, IMAGE_SCN_MEM_EXECUTE};
use object::read::elf::{FileHeader, ProgramHeader};
use object::read::pe::ImageNtHeaders;
use object::{Endianness, FileKind, LittleEndian};

/// The headers of a loaded image are read from its first page, which is always mapped.
const HEADER_BYTES: usize = 0x1000;

/// The executable parts of a loaded module as (offset from `base`, size): the executable
/// sections of a PE image, the executable segments of an ELF one. Both are 64-bit x86-64
/// only. The tests map Windows images on a Linux host too, so either format is accepted.
#[cfg(any(feature = "server", feature = "client"))]
pub(crate) unsafe fn executable_regions(
    base: *const u8,
) -> Result<Vec<(usize, usize)>, &'static str> {
    // SAFETY: the caller passes the base of a mapped module, whose first page is readable.
    let head = unsafe { std::slice::from_raw_parts(base, HEADER_BYTES) };
    match FileKind::parse(head) {
        Ok(FileKind::Pe64) => pe_regions(head),
        Ok(FileKind::Elf64) => elf_regions(head),
        Ok(_) => Err("module is not a 64-bit PE or ELF image"),
        Err(_) => Err("module is not a PE or ELF image"),
    }
}

/// Where the region (of `executable_regions`) that has `address` in it ends.
pub(crate) fn code_end(
    base: *const u8,
    regions: &[(usize, usize)],
    address: usize,
) -> Option<usize> {
    let at = address.wrapping_sub(base as usize);
    let mut ends = regions.iter().filter(|(va, _)| *va <= at);
    ends.find(|(va, size)| at < va + size)
        .map(|(va, size)| base as usize + va + size)
}

fn pe_regions(head: &[u8]) -> Result<Vec<(usize, usize)>, &'static str> {
    const BAD: &str = "module has no valid PE header";
    let dos = ImageDosHeader::parse(head).map_err(|_| BAD)?;
    let mut offset = u64::from(dos.nt_headers_offset());
    let (nt, _) = ImageNtHeaders64::parse(head, &mut offset).map_err(|_| BAD)?;
    let sections = nt.sections(head, offset).map_err(|_| BAD)?;
    Ok(sections
        .iter()
        .filter(|s| s.characteristics.get(LittleEndian).0 & IMAGE_SCN_MEM_EXECUTE.0 != 0)
        .map(|s| {
            (
                s.virtual_address.get(LittleEndian) as usize,
                s.virtual_size.get(LittleEndian) as usize,
            )
        })
        .collect())
}

fn elf_regions(head: &[u8]) -> Result<Vec<(usize, usize)>, &'static str> {
    const BAD: &str = "module has no valid ELF header";
    let header = FileHeader64::<Endianness>::parse(head).map_err(|_| BAD)?;
    let endian = header.endian().map_err(|_| BAD)?;
    if header.e_machine(endian) != EM_X86_64 {
        return Err("module is not a 64-bit x86-64 ELF image");
    }
    let segments = header.program_headers(endian, head).map_err(|_| BAD)?;
    Ok(segments
        .iter()
        .filter(|p| p.p_type(endian) == PT_LOAD && p.p_flags(endian).0 & PF_X.0 != 0)
        .map(|p| (p.p_vaddr(endian) as usize, p.p_memsz(endian) as usize))
        .collect())
}

/// The start of the function that the code at `at` is in, from the tables a module carries to
/// unwind its stack: a match inside a function finds its entry without counting bytes back to it.
///
/// # Safety
/// `base` must be a mapped module.
#[cfg(feature = "server")]
pub(crate) unsafe fn function_start(
    base: *const u8,
    at: *const u8,
) -> Result<*mut u8, &'static str> {
    let rva = (at as usize)
        .checked_sub(base as usize)
        .and_then(|rva| u32::try_from(rva).ok())
        .ok_or("the code is not in the module")?;
    unsafe {
        let head = std::slice::from_raw_parts(base, HEADER_BYTES);
        let start = match FileKind::parse(head) {
            Ok(FileKind::Pe64) => pe_function(base, head, rva),
            _ => elf_function(base, head, rva),
        };
        start
            .map(|start| base.add(start as usize).cast_mut())
            .ok_or("the module's unwind table does not have this function")
    }
}

/// Searches `.pdata`, a sorted list of (start, end, unwind info).
#[cfg(feature = "server")]
unsafe fn pe_function(base: *const u8, head: &[u8], rva: u32) -> Option<u32> {
    let mut offset = u64::from(ImageDosHeader::parse(head).ok()?.nt_headers_offset());
    let (_, directories) = ImageNtHeaders64::parse(head, &mut offset).ok()?;
    let (table, size) = directories
        .get(IMAGE_DIRECTORY_ENTRY_EXCEPTION)?
        .address_range();
    unsafe {
        let list = std::slice::from_raw_parts(
            base.add(table as usize).cast::<[u32; 3]>(),
            size as usize / size_of::<[u32; 3]>(),
        );
        let mut entry = list[..list.partition_point(|f| f[0] <= rva)]
            .last()
            .copied()
            .filter(|f| rva < f[1])?;
        // A part of a function refers to the entry of the part it belongs to, which follows
        // its unwind codes (an even number of 16-bit ones).
        for _ in 0..8 {
            const CHAINED: u8 = 4;
            let info = base.add(entry[2] as usize);
            if info.read() >> 3 & CHAINED == 0 {
                return Some(entry[0]);
            }
            let codes = usize::from(info.add(2).read()).next_multiple_of(2);
            entry = info.add(4 + 2 * codes).cast::<[u32; 3]>().read_unaligned();
        }
    }
    None
}

/// Searches `.eh_frame_hdr`, a sorted list of (function, its entry in `.eh_frame`), both relative
/// to the header.
#[cfg(feature = "server")]
unsafe fn elf_function(base: *const u8, head: &[u8], rva: u32) -> Option<u32> {
    let header = FileHeader64::<Endianness>::parse(head).ok()?;
    let endian = header.endian().ok()?;
    let table = header
        .program_headers(endian, head)
        .ok()?
        .iter()
        .find(|p| p.p_type(endian) == PT_GNU_EH_FRAME)?
        .p_vaddr(endian) as usize;
    unsafe {
        let header = base.add(table);
        // Version 1, a relative pointer, a 32-bit count, and pairs of 32-bit offsets: what every
        // linker writes.
        if header.cast::<[u8; 4]>().read() != [1, 0x1b, 3, 0x3b] {
            return None;
        }
        let count = header.add(8).cast::<u32>().read() as usize;
        let entries = std::slice::from_raw_parts(header.add(12).cast::<[i32; 2]>(), count);
        let entry_at = |f: &[i32; 2]| table as i64 + i64::from(f[0]);
        let last = entries[..entries.partition_point(|f| entry_at(f) <= i64::from(rva))].last()?;
        // The entry's length, id, start and size, each 32 bits.
        let size = header.offset(last[1] as isize).cast::<[u32; 4]>().read()[3];
        let first = u32::try_from(entry_at(last)).ok()?;
        (rva - first < size).then_some(first)
    }
}
