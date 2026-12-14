//! Links dav1d (the AV1 decoder, with Phonon's keep-partial patch, DECISIONS E8) and
//! compiles the thin C layer over it (core/third_party/dav1d/phonon_dav1d.c).
//!
//! The library is built beforehand by core/third_party/dav1d/build.py into
//! <dir>/dav1d/<target>/{include,lib}; <dir> is PHONON_DAV1D_DIR if set, otherwise the
//! first folder above this build's OUT_DIR that has it (the cargo target folder:
//! %CARGO_TARGET_DIR%, the same for cargo, maturin and cargo-ndk).

use std::path::{Path, PathBuf};

fn main() {
    let target = std::env::var("TARGET").unwrap();
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let third = Path::new(env!("CARGO_MANIFEST_DIR")).join("../third_party/dav1d");
    println!("cargo:rerun-if-env-changed=PHONON_DAV1D_DIR");
    println!("cargo:rerun-if-changed={}", third.join("phonon_dav1d.c").display());
    println!("cargo:rerun-if-changed={}", third.join("keep-partial.patch").display());

    let found = match std::env::var_os("PHONON_DAV1D_DIR") {
        Some(d) => Some(PathBuf::from(d).join(&target)),
        None => out_dir.ancestors().map(|a| a.join("dav1d").join(&target))
            .find(|p| p.join("lib").join("libdav1d.a").exists()),
    };
    let Some(prefix) = found.filter(|p| p.join("lib").join("libdav1d.a").exists()) else {
        panic!("\n\ndav1d for {target} is not built. Run once (about 3 minutes):\n\n    \
                & $py core/third_party/dav1d/build.py\n\n\
                (docs/COMMANDS.md 1; it builds dav1d with Phonon's keep-partial patch into \
                %CARGO_TARGET_DIR%/dav1d)\n\n");
    };
    let lib = prefix.join("lib");
    println!("cargo:rerun-if-changed={}", lib.join("libdav1d.a").display());

    cc::Build::new()
        .file(third.join("phonon_dav1d.c"))
        .include(prefix.join("include"))
        .warnings(true)
        .compile("phonon_dav1d");
    println!("cargo:rustc-link-search=native={}", lib.display());
    // meson names the static library libdav1d.a on every platform (MSVC included):
    // "verbatim" links the file by that exact name
    println!("cargo:rustc-link-lib=static:+verbatim=libdav1d.a");
    // dav1d uses pthreads; Android has them in libc (no libpthread to link)
    if target.contains("linux") && !target.contains("android") {
        println!("cargo:rustc-link-lib=pthread");
    }
}
