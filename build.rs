// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Margen67
// Embeds the short commit hash as the build number, so a stale module in the game
// folder is easy to spot.
use std::process::Command;

/// Fails the build if a commit in the history has a `Claude-Session` trailer (see CLAUDE.md).
/// Does nothing without one, or where there is no git history to read.
fn reject_session_trailers() {
    let Ok(log) = Command::new("git")
        .args(["log", "--format=%h", "--grep=^Claude-Session:"])
        .output()
    else {
        return;
    };
    let found = String::from_utf8_lossy(&log.stdout);
    let found: Vec<&str> = found.split_whitespace().collect();
    assert!(
        found.is_empty(),
        "commits with a Claude-Session trailer, remove it from their messages: {}",
        found.join(" ")
    );
}

fn main() {
    reject_session_trailers();
    let from_git = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let from_env = std::env::var("GITHUB_SHA")
        .ok()
        .filter(|s| s.len() >= 7)
        .map(|s| s[..7].to_owned());
    let build = from_git
        .or(from_env)
        .unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=WL_BUILD={build}");
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/refs/heads");
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
}
