// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::expect_used, clippy::panic)] // Build scripts report failure via panic/expect; that is cargo's normal build-error path.
//! Builds lensfun (pinned submodule) as a static lib via its own `CMake`.
//!
//! Layout: everything lands under `OUT_DIR` (inside `target/`). Only the
//! `lensfun` library target is built (static, Release); tools, apps, tests,
//! docs, helper scripts, and the python package are all off. Floating-point
//! flags are the compiler default (same as the Homebrew formula builds the
//! reference dylib with, and same as the rawspeed seat): the self-built lib
//! must be bit-identical to the dylib the baseline oracle binary links, and
//! the A/B probe pins that bit-wise. Cost, stated plainly: results may shift
//! with the compiler version's fused-multiply-add choices. This repo does no
//! reproducible builds and promises no cross-machine bit-identity.
//!
//! After re-pinning the submodule, `touch` this file to force a rebuild
//! (cargo cannot watch the gitlink).

use std::env;
use std::path::{Path, PathBuf};

/// Workspace root: `crates/lightamer-lensfun/` lives two levels below it.
fn workspace_root() -> PathBuf {
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("B8-0: CARGO_MANIFEST_DIR unset");
    Path::new(&manifest)
        .join("..")
        .join("..")
        .canonicalize()
        .expect("B8-0: cannot canonicalize workspace root")
}

/// Ninja/make parallelism (repo discipline caps at 6).
const JOBS: &str = "-j6";

/// Not a `cfg!` test: a build script is compiled for the host, while the C
/// deps must match the crate's target, so ask cargo for the target OS.
fn is_macos() -> bool {
    env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos")
}

/// Submodule files cargo watches (it cannot watch the gitlink itself).
const WATCHED: &[&str] = &[
    "CMakeLists.txt",
    "libs/CMakeLists.txt",
    "libs/lensfun/CMakeLists.txt",
    "include/lensfun/lensfun.h.in",
    "include/lensfun/config.h.in.cmake",
    "libs/lensfun/auxfun.cpp",
    "libs/lensfun/camera.cpp",
    "libs/lensfun/cpuid.cpp",
    "libs/lensfun/database.cpp",
    "libs/lensfun/lens.cpp",
    "libs/lensfun/mod-color-sse.cpp",
    "libs/lensfun/mod-color-sse2.cpp",
    "libs/lensfun/mod-color.cpp",
    "libs/lensfun/mod-coord-sse.cpp",
    "libs/lensfun/mod-coord.cpp",
    "libs/lensfun/mod-subpix.cpp",
    "libs/lensfun/modifier.cpp",
    "libs/lensfun/mount.cpp",
];

fn main() {
    let root = workspace_root();
    let lf_src = root.join("external").join("lensfun");
    assert!(
        lf_src.join("CMakeLists.txt").is_file(),
        "B8-0: lensfun submodule missing at {} (run `git submodule update --init external/lensfun`)",
        lf_src.display()
    );

    // lensfun's floor is `cmake_minimum_required(VERSION 2.8.12)`; CMake 4
    // refuses that unless the compat floor is raised (same workaround the
    // Homebrew formula uses: `CMAKE_POLICY_VERSION_MINIMUM=3.5`).
    let mut config = cmake::Config::new(&lf_src);
    config.define("CMAKE_BUILD_TYPE", "Release");
    if is_macos() {
        config
            .define("CMAKE_OSX_ARCHITECTURES", "arm64")
            .define("CMAKE_OSX_DEPLOYMENT_TARGET", "27.0")
            .define("CMAKE_PREFIX_PATH", "/opt/homebrew");
    }
    config
        .define("BUILD_STATIC", "ON")
        .define("BUILD_TESTS", "OFF")
        .define("BUILD_LENSTOOL", "OFF")
        .define("BUILD_DOC", "OFF")
        .define("INSTALL_HELPER_SCRIPTS", "OFF")
        // `apps/CMakeLists.txt` builds a python package under `IF(PYTHON)`;
        // pre-empt the `FIND_PROGRAM` so that leg stays off.
        .define("PYTHON", "")
        .env("CMAKE_POLICY_VERSION_MINIMUM", "3.5");
    if is_macos() {
        // glib comes from a Homebrew keg, which pkg-config does not see by
        // default; elsewhere the system copy is on the default search path.
        config.env(
            "PKG_CONFIG_PATH",
            "/opt/homebrew/lib/pkgconfig:/opt/homebrew/opt/glib/lib/pkgconfig",
        );
    }
    let dst = config.build_arg(JOBS).build();

    let lib = dst.join("lib").join("liblensfun.a");
    assert!(
        lib.is_file(),
        "B8-0: lensfun static lib missing at {}",
        lib.display()
    );
    let include = dst.join("include");
    assert!(
        include.join("lensfun").join("lensfun.h").is_file(),
        "B8-0: generated lensfun.h missing under {}",
        include.display()
    );

    // Link: our static lensfun + glib + the C++ runtime. On macOS glib is a
    // Homebrew dylib with an absolute install name (no rpath needed) and the
    // runtime is libc++; elsewhere both are system copies. These lines
    // propagate to downstream crates, so lightamer-oracle's lens fragments
    // link the same library by just depending on this crate.
    println!(
        "cargo:rustc-link-search=native={}",
        dst.join("lib").display()
    );
    println!("cargo:rustc-link-lib=static=lensfun");
    if is_macos() {
        println!("cargo:rustc-link-search=native=/opt/homebrew/opt/glib/lib");
    }
    println!("cargo:rustc-link-lib=dylib=glib-2.0");
    println!(
        "cargo:rustc-link-lib={}",
        if is_macos() { "c++" } else { "stdc++" }
    );

    // Header dir for downstream build scripts (`DEP_LENSFUN_INCLUDE`).
    // Consumers need only `lensfun/lensfun.h` (it includes nothing but
    // `<stddef.h>`); `config.h` stays internal to the library build.
    println!("cargo:include={}", include.display());

    for file in WATCHED {
        println!("cargo:rerun-if-changed=../../external/lensfun/{file}");
    }
}
