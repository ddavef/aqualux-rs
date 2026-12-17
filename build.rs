// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ddavef aqualux-rs

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn push_darwin_rt_dir(candidates: &mut Vec<PathBuf>, base: &Path) {
    let darwin_sub = base.join("lib").join("darwin");
    if darwin_sub.is_dir() {
        candidates.push(darwin_sub);
    }
    if base.file_name().and_then(|n| n.to_str()) == Some("darwin") && base.is_dir() {
        candidates.push(base.to_path_buf());
    }
}

fn find_clang_rt_osx_dir() -> Option<PathBuf> {
    let target = env::var("TARGET").unwrap_or_default();
    let cc_target_key = format!("CC_{}", target.replace('-', "_"));
    let cc = env::var(&cc_target_key)
        .or_else(|_| env::var("CC"))
        .unwrap_or_else(|_| "clang".to_string());

    let mut candidates = Vec::new();
    if let Ok(out) = Command::new(&cc).arg("--print-resource-dir").output()
        && out.status.success()
    {
        let dir = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !dir.is_empty() {
            push_darwin_rt_dir(&mut candidates, Path::new(&dir));
        }
    }
    if let Ok(out) = Command::new(&cc).arg("--print-search-dirs").output()
        && out.status.success()
    {
        let stdout = String::from_utf8_lossy(&out.stdout);
        for line in stdout.lines() {
            if let Some(rest) = line.strip_prefix("libraries:") {
                let raw = rest.trim().trim_start_matches('=');
                for entry in env::split_paths(raw) {
                    push_darwin_rt_dir(&mut candidates, &entry);
                }
            }
        }
    }

    candidates
        .iter()
        .find(|dir| dir.join("libclang_rt.osx.a").exists())
        .cloned()
        .or_else(|| candidates.into_iter().next())
}

fn main() {
    println!("cargo::rerun-if-env-changed=CC");
    println!("cargo::rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    // SDL3 Objective-C availability guards (`@available(...)`) reference
    // `___isPlatformVersionAtLeast` from clang_rt.osx, which rustc's `-nodefaultlibs` omits.
    if let Some(dir) = find_clang_rt_osx_dir() {
        println!("cargo::rustc-link-search=native={}", dir.display());
        println!("cargo::rustc-link-lib=clang_rt.osx");
    }
}
