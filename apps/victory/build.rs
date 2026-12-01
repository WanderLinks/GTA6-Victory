//! victory.exe exports `D3D12SDKVersion` and `D3D12SDKPath` (main.rs): Windows'
//! Direct3D 12 reads them from the process's executable to load Microsoft's
//! newer runtime from `D3D12\` beside it. An executable exports nothing by
//! itself, so the linker is told to.
//!
//! Direct3D 12 reads `D3D12SDKVersion` when `d3d12.dll` is loaded. Imported the
//! usual way, it is loaded before `main` runs, so the version `main` sets from
//! the `D3D12` folder (or Windows' own, without one) came too late and every
//! start asked for 614. Loaded on its first use instead, it reads that version.
//!
//! `/EXPORT:` and `/DELAYLOAD:` are MSVC's. A GNU linker takes the same two
//! names from a module definition file, and exporting them there also keeps
//! them from `--gc-sections`; without it the executable's export directory is
//! empty, Windows never sees a version, and every start asks its own Direct3D
//! 12 for shader model 6.6 — which Windows 10's stops at 6.5, so the game is
//! refused before a frame is drawn. `d3d12.dll` is imported the usual way
//! there: loaded before `main`, it reads the 614 the static starts with, which
//! is the version the `D3D12` folder holds.
fn main() {
    match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => {
            println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKVersion,DATA");
            println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKPath,DATA");
            println!("cargo:rustc-link-arg-bins=/DELAYLOAD:d3d12.dll");
            println!("cargo:rustc-link-arg-bins=delayimp.lib");
        }
        _ => {
            let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
            let def = std::path::Path::new(&out).join("victory-exports.def");
            std::fs::write(&def, "EXPORTS\nD3D12SDKVersion DATA\nD3D12SDKPath DATA\n")
                .expect("the .def is written into OUT_DIR");
            println!("cargo:rustc-link-arg-bins={}", def.display());
        }
    }
    ship_locales();
}

/// Copies the repository's `locales/` folder next to the built executable so
/// the runtime's "locales beside the executable" search finds the translations
/// without any environment variable.
///
/// Path layout in a standard build:
/// * `CARGO_MANIFEST_DIR` is `apps/victory`, so two `..` reach the repo root,
///   where the source `locales/` lives;
/// * `OUT_DIR` is `<profile>/build/<pkg>/out`, so three `..` reach the profile
///   directory that holds `victory.exe`, beside which the folder is placed.
///
/// Locales are optional: if the copy cannot be made, a warning is emitted and
/// the build still succeeds, with the runtime falling back to English.
fn ship_locales() {
    let manifest_dir = std::path::PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"),
    );
    let source = manifest_dir.join("..").join("..").join("locales");

    // Re-run the copy whenever a locale file is added, removed or changed.
    println!("cargo:rerun-if-changed={}", source.display());

    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let target = out_dir.join("..").join("..").join("..").join("locales");

    // Copy without removing the destination: the same folder is a documented
    // place for user-provided external `.toml` catalogs, so wiping it would
    // delete those files on every rebuild. `copy_dir` overwrites the bundled
    // files and leaves unrelated user additions untouched.
    if let Err(err) = copy_dir(&source, &target) {
        println!("cargo:warning=could not ship locales next to the executable: {err}");
    }
}

/// Recursively copies a directory, creating the destination as needed.
fn copy_dir(source: &std::path::Path, target: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(target)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = target.join(entry.file_name());
        if from.is_dir() {
            copy_dir(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}
