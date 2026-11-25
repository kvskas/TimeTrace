use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let windows = tauri_build::WindowsAttributes::new()
        .app_manifest(include_str!("app.manifest"));
    tauri_build::try_build(
        tauri_build::Attributes::new().windows_attributes(windows),
    )
    .expect("failed to run tauri-build");

    embed_test_comctl6_manifest();
}

/// Embed a Common-Controls v6 manifest into Windows test binaries so `cargo test`
/// can resolve `TaskDialogIndirect` imported by `rfd` / `tauri-plugin-dialog`
/// without failing with STATUS_ENTRYPOINT_NOT_FOUND (0xc0000139).
fn embed_test_comctl6_manifest() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = match env::var_os("OUT_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => return,
    };

    let manifest_path = out_dir.join("timetrace_test.manifest");
    let rc_path = out_dir.join("timetrace_test.rc");
    let manifest_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"
      />
    </dependentAssembly>
  </dependency>
</assembly>
"#;

    if fs::write(&manifest_path, manifest_xml).is_err() {
        return;
    }

    let rc_content = format!(
        "1 24 \"{}\"
",
        manifest_path.to_string_lossy().replace('\\', "/")
    );
    if fs::write(&rc_path, rc_content).is_err() {
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "gnu" {
        let obj_path = out_dir.join("timetrace_test_manifest.o");
        let status = Command::new("windres")
            .args([
                "-i",
                &rc_path.to_string_lossy(),
                "-o",
                &obj_path.to_string_lossy(),
                "-O",
                "coff",
            ])
            .status();
        if let Ok(s) = status {
            if s.success() && obj_path.exists() {
                println!("cargo:rustc-link-arg-tests={}", obj_path.display());
            }
        }
    } else if target_env == "msvc" {
        let res_path = out_dir.join("timetrace_test_manifest.res");
        let status = Command::new("rc")
            .args([
                "/nologo",
                "/fo",
                &res_path.to_string_lossy(),
                &rc_path.to_string_lossy(),
            ])
            .status();
        if let Ok(s) = status {
            if s.success() && res_path.exists() {
                println!("cargo:rustc-link-arg-tests={}", res_path.display());
            }
        }
    }
}
