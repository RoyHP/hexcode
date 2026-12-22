//! Builds the dictation helper (`src/dictation/helper.swift`) with the
//! Swift compiler and puts it beside the app's own program, as
//! `hexcode-dictate`: `target/<profile>/hexcode-dictate`, which is where
//! the app looks for it (see `src/dictation/engine.rs`) and where
//! `scripts/bundle.sh` takes it from.
//!
//! The speech framework it uses is Swift's alone and came with macOS 26,
//! so this needs a Swift compiler and a macOS SDK of 26 or later (Xcode
//! 26, or its command line tools). Where there is none the build goes on
//! without the helper, with a warning, and the app says dictation was
//! not built in. `HEXCODE_SWIFT_DEVELOPER_DIR` names another Xcode to
//! compile it with (the `Developer` folder inside one), for a machine
//! whose usual Xcode is older: only the helper is built with that one,
//! the app itself as ever.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const SOURCE: &str = "src/dictation/helper.swift";
const NAME: &str = "hexcode-dictate";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={SOURCE}");
    println!("cargo:rerun-if-changed=packaging/app.env");
    println!("cargo:rerun-if-env-changed=HEXCODE_SWIFT_DEVELOPER_DIR");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    // `target/<profile>/build/hexcode-<hash>/out`, or since Rust 1.100
    // `target/<profile>/build/hexcode/<hash>/out`: the program is beside
    // `build`, however deep under it this is.
    let Some(beside) = out
        .ancestors()
        .find(|path| path.file_name().is_some_and(|name| name == "build"))
        .and_then(Path::parent)
        .map(Path::to_path_buf)
    else {
        warn(&format!(
            "there is no telling where the program goes from {}",
            out.display()
        ));
        return;
    };
    let placed = beside.join(NAME);
    // (The helper where it is put is not watched: this writes it, and a
    // build would then never be the last. One taken away from there is
    // made again when the source next changes, or after `cargo clean`.)
    match build(&out) {
        Ok(built) => {
            // Put in place whole, as a new file: a program changed where
            // it lies is refused by macOS the next time it is run.
            let staged = beside.join(format!(".{NAME}.new"));
            let done = fs::copy(&built, &staged).and_then(|_| fs::rename(&staged, &placed));
            if let Err(e) = done {
                let _ = fs::remove_file(&staged);
                let _ = fs::remove_file(&placed);
                warn(&format!("the helper could not be put in place: {e}"));
            }
        }
        // One from an earlier build is not left to be taken for this
        // build's, unless it is this source's: made since the source was
        // last changed, by a build that had what this one lacks (another
        // shell, with the Xcode named that this one was not given).
        Err(why) if newer(&placed, Path::new(SOURCE)) => {
            println!(
                "cargo:warning=dictation: the helper was not built again ({why}); the one built before is kept"
            );
        }
        Err(why) => {
            let _ = fs::remove_file(&placed);
            warn(&why);
        }
    }
}

/// Whether a file is there and was written after another was.
fn newer(file: &Path, than: &Path) -> bool {
    let written = |path: &Path| fs::metadata(path).and_then(|meta| meta.modified()).ok();
    matches!((written(file), written(than)), (Some(file), Some(than)) if file > than)
}

fn warn(why: &str) {
    println!("cargo:warning=dictation is not built in: {why}");
    println!(
        "cargo:warning=(it needs a Swift compiler and a macOS SDK of 26 or later; see docs/development.md)"
    );
}

/// The oldest macOS the app runs on, as `packaging/app.env` says it: the
/// helper is built for the same.
fn oldest_macos() -> String {
    fs::read_to_string("packaging/app.env")
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                let version = line.trim().strip_prefix("MIN_MACOS=")?;
                Some(version.trim_matches('"').to_owned())
            })
        })
        .filter(|version| {
            !version.is_empty() && version.chars().all(|c| c.is_ascii_digit() || c == '.')
        })
        .unwrap_or_else(|| "13.0".to_owned())
}

fn build(out: &Path) -> Result<PathBuf, String> {
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        other => return Err(format!("no Swift target for {other:?}")),
    };
    let built = out.join(NAME);
    let mut swiftc = Command::new("/usr/bin/xcrun");
    if let Some(dir) = env::var_os("HEXCODE_SWIFT_DEVELOPER_DIR").filter(|dir| !dir.is_empty()) {
        // (With that Xcode's own SDK, whatever SDK the rest of the build
        // was pointed at.)
        swiftc.env("DEVELOPER_DIR", dir).env_remove("SDKROOT");
    }
    swiftc
        .arg("swiftc")
        .args(["-parse-as-library", "-swift-version", "5", "-O"])
        .arg("-target")
        .arg(format!("{arch}-apple-macos{}", oldest_macos()))
        // (What the compiler keeps between runs stays in the build's own
        // folder.)
        .arg("-module-cache-path")
        .arg(out.join("swift-modules"))
        .arg("-o")
        .arg(&built)
        .arg(SOURCE);
    let output = swiftc
        .output()
        .map_err(|e| format!("the Swift compiler could not be run: {e}"))?;
    if output.status.success() && built.is_file() {
        return Ok(built);
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let first = said
        .lines()
        .find(|line| line.contains("error"))
        .or_else(|| said.lines().next())
        .unwrap_or("the Swift compiler failed")
        .trim();
    Err(first.chars().take(300).collect())
}
