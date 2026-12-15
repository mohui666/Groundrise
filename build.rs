//! SwiftUI is linked only into the Mac UI binary. Neither the connection
//! helper nor the shared runtime links against Swift.
use std::{env, fs, path::PathBuf, process::Command};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=ui/macos");
    match env::var("CARGO_CFG_TARGET_OS")?.as_str() {
        "windows" => return windows_resource(),
        "macos" => {}
        _ => return Ok(()),
    }
    let output =
        PathBuf::from(env::var_os("OUT_DIR").ok_or("missing output dir")?).join("GroundriseUI.o");
    let mut sources = fs::read_dir("ui/macos")?
        .map(|e| e.map(|v| v.path()))
        .collect::<Result<Vec<_>, _>>()?;
    sources.retain(|s| s.extension().is_some_and(|v| v == "swift"));
    sources.sort();
    let arch = match env::var("CARGO_CFG_TARGET_ARCH")?.as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => return Err("unsupported Mac target".into()),
    };
    let target = format!("{arch}-apple-macosx15.0");
    let flags = Command::new("xcrun")
        .args(["swiftc", "-print-target-info", "-target", &target])
        .output()?;
    let meta: serde_json::Value = serde_json::from_slice(&flags.stdout)?;
    let mut cmd = Command::new("xcrun");
    cmd.args([
        "swiftc",
        "-parse-as-library",
        "-swift-version",
        "5",
        "-target",
        &target,
        "-module-name",
        "GroundriseUI",
        "-whole-module-optimization",
        "-import-objc-header",
        "ui/macos/Bridge.h",
        "-emit-object",
    ]);
    cmd.arg("-file-prefix-map")
        .arg(format!("{}=.", env::var("CARGO_MANIFEST_DIR")?));
    if env::var("PROFILE")? == "release" {
        cmd.arg("-O");
    } else {
        cmd.args(["-Onone", "-D", "GR_PREVIEW"]);
    }
    let status = cmd.args(sources).arg("-o").arg(&output).status()?;
    if !status.success() {
        return Err("SwiftUI compilation failed".into());
    }
    for path in meta["paths"]["runtimeLibraryPaths"]
        .as_array()
        .ok_or("missing Swift runtime")?
    {
        if let Some(dir) = path.as_str() {
            println!("cargo:rustc-link-arg-bin=groundrise=-L{dir}");
        }
    }
    println!("cargo:rustc-link-arg-bin=groundrise=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rustc-link-arg-bin=groundrise={}", output.display());
    // Optimized Swift availability checks use Clang's Darwin runtime. rustc
    // passes -nodefaultlibs, so ask the selected Xcode for its exact archive.
    let clang = Command::new("xcrun")
        .args([
            "clang",
            "-target",
            &target,
            "--print-file-name=libclang_rt.osx.a",
        ])
        .output()?;
    let archive = String::from_utf8(clang.stdout)?;
    if !clang.status.success() || !std::path::Path::new(archive.trim()).is_file() {
        return Err("Xcode's macOS compiler runtime was not found".into());
    }
    println!("cargo:rustc-link-arg-bin=groundrise={}", archive.trim());
    Ok(())
}

fn windows_resource() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=assets/brand/groundrise.ico");
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("missing output directory")?);
    let rc = out.join("groundrise.rc");
    fs::write(&rc, "1 ICON \"assets/brand/groundrise.ico\"\n")?;
    let msvc = env::var("CARGO_CFG_TARGET_ENV")? == "msvc";
    let file = out.join(if msvc {
        "groundrise.res"
    } else {
        "groundrise.o"
    });
    let status = if msvc {
        Command::new("rc.exe")
            .arg("/nologo")
            .arg("/fo")
            .arg(&file)
            .arg(&rc)
            .status()
    } else {
        let windres = if cfg!(windows) {
            "windres"
        } else {
            "x86_64-w64-mingw32-windres"
        };
        Command::new(windres)
            .args(["-O", "coff", "-i"])
            .arg(&rc)
            .arg("-o")
            .arg(&file)
            .status()
    };
    match status {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bin=groundrise={}", file.display()),
        _ => println!(
            "cargo:warning=Windows SDK resource compiler not available, using the runtime window icon."
        ),
    }
    Ok(())
}
