// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67

use crate::*;
use memchr::arch::all::packedpair::HeuristicFrequencyRank;
use memchr::memmem::FinderBuilder;

/// The alternatives of a signature: one per game build, separated by `|`.
pub(crate) fn alternatives(sig: &str) -> impl Iterator<Item = &str> {
    sig.split('|').map(str::trim)
}

pub(crate) fn parse_sig(sig: &str) -> Vec<Option<u8>> {
    sig.split_whitespace()
        .map(|b| {
            if b == "??" {
                None
            } else {
                Some(u8::from_str_radix(b, 16).expect("bad signature byte"))
            }
        })
        .collect()
}

/// How common a byte is in x86-64 code, for `memchr` to look for the rare ones of a pattern: its
/// own table is made for text, where it takes zeros for rare.
struct InCode;

impl HeuristicFrequencyRank for InCode {
    fn rank(&self, byte: u8) -> u8 {
        match byte {
            // Below the highest rank, so that a run of zeros still counts for more than no run.
            0 => 250,
            0x48 | 0xFF | 0x8B => 200,
            0x01 | 0x0F | 0x24 | 0x41 | 0x44 | 0x4C | 0x83 | 0x85 | 0x89 | 0x8D | 0xC0 | 0xCC
            | 0xE8 => 150,
            _ => 50,
        }
    }
}

/// The run of fixed (non-wildcard) bytes of `pat` that code has the least of, as (start, bytes).
fn rarest_fixed_run(pat: &[Option<u8>]) -> (usize, Vec<u8>) {
    let mut start = 0;
    pat.split(Option::is_none)
        .map(|run| {
            let at = start;
            start += run.len() + 1;
            (at, run.iter().flatten().copied().collect::<Vec<u8>>())
        })
        .max_by_key(|(_, run)| {
            run.iter()
                .map(|&b| usize::from(u8::MAX - InCode.rank(b)))
                .sum::<usize>()
        })
        .unwrap_or_default()
}

/// Offsets of every match of `pat` in `hay`, in order. `memchr` finds the rarest fixed run
/// of the pattern (SIMD), and only the places where it occurs are checked against the
/// whole pattern, wildcards included.
pub(crate) fn find_all(hay: &[u8], pat: &[Option<u8>]) -> Vec<usize> {
    if pat.is_empty() || hay.len() < pat.len() {
        return Vec::new();
    }
    let last = hay.len() - pat.len();
    let (start, anchor) = rarest_fixed_run(pat);
    if anchor.is_empty() {
        // nothing but wildcards: every position matches
        return (0..=last).collect();
    }
    let finder = FinderBuilder::new().build_forward_with_ranker(InCode, &anchor);
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(rel) = finder.find(&hay[from..]) {
        let at = from + rel;
        from = at + 1; // matches may overlap
        let Some(i) = at.checked_sub(start) else {
            continue;
        };
        if i > last {
            break;
        }
        if pat
            .iter()
            .zip(&hay[i..])
            .all(|(p, h)| p.is_none_or(|b| b == *h))
        {
            out.push(i);
        }
    }
    out
}

/// Every match of any alternative of `sig` in `hay`.
#[cfg(any(feature = "server", feature = "client", test))]
pub(crate) fn find_sig(hay: &[u8], sig: &str) -> Vec<usize> {
    let mut found: Vec<usize> = alternatives(sig)
        .flat_map(|alt| find_all(hay, &parse_sig(alt)))
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// Every match of a signature in the executable parts of the module.
#[cfg(any(feature = "server", feature = "client"))]
pub(crate) unsafe fn scan_sig_all(
    base: *const u8,
    sig: &str,
) -> Result<Vec<*mut u8>, &'static str> {
    unsafe {
        let mut found: Vec<*mut u8> = Vec::new();
        for (va, size) in executable_regions(base)? {
            let region = std::slice::from_raw_parts(base.add(va), size);
            for off in find_sig(region, sig) {
                found.push(base.add(va + off).cast_mut());
            }
        }
        if found.is_empty() {
            return Err("signature not found (different game build?)");
        }
        Ok(found)
    }
}

/// Same, for a signature that must match exactly once.
#[cfg(any(feature = "server", feature = "client"))]
pub(crate) unsafe fn scan_sig(base: *const u8, sig: &str) -> Result<*mut u8, &'static str> {
    unsafe {
        let found = scan_sig_all(base, sig)?;
        if found.len() == 1 {
            Ok(found[0])
        } else {
            Err("signature is ambiguous")
        }
    }
}
