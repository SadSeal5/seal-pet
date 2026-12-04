use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("failed to read assets dir {}: {e}", dir.display()))
        .map(|entry| entry.expect("dir entry").path())
        .collect();
    entries.sort();

    for path in entries {
        if path.is_dir() {
            collect_files(root, &path, out);
        } else if path.is_file() {
            println!("cargo:rerun-if-changed={}", path.display());
            let rel = path.strip_prefix(root).expect("strip assets prefix");
            let key = rel
                .components()
                .filter_map(|c| match c {
                    Component::Normal(s) => s.to_str(),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("/");
            out.push((key, path));
        }
    }
}

fn write_if_changed(path: &Path, content: &str) {
    if let Ok(existing) = fs::read_to_string(path) {
        if existing == content {
            return;
        }
    }
    fs::write(path, content).unwrap_or_else(|e| panic!("failed to write {}: {e}", path.display()));
}

fn generate_embedded_assets(assets_dir: &Path, out_dir: &Path) {
    let mut files = Vec::new();
    collect_files(assets_dir, assets_dir, &mut files);
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut code = String::from("pub const ASSET_KEYS: &[&str] = &[\n");
    for (key, _) in &files {
        code.push_str(&format!("    {:?},\n", key));
    }
    code.push_str(
        "];\n\npub fn get(rel_path: &str) -> Option<&'static [u8]> {\n    match rel_path {\n",
    );
    for (key, abs_path) in &files {
        code.push_str(&format!(
            "        {:?} => Some(include_bytes!({:?})),\n",
            key,
            abs_path.to_string_lossy().as_ref()
        ));
    }
    code.push_str("        _ => None,\n    }\n}\n");

    write_if_changed(&out_dir.join("embedded_assets.rs"), &code);
}

fn sdk_arch_dir() -> &'static str {
    match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    }
}

fn parse_sdk_version(name: &str) -> Option<(u32, u32, u32, u32)> {
    let mut parts = name.split('.');
    let a = parts.next()?.parse().ok()?;
    let b = parts.next()?.parse().ok()?;
    let c = parts.next()?.parse().ok()?;
    let d = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((a, b, c, d))
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let cand = dir.join("rc.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }

    let arch = sdk_arch_dir();
    if let Some(bin_dir) = env::var_os("WindowsSdkVerBinPath") {
        let cand = PathBuf::from(bin_dir).join(arch).join("rc.exe");
        if cand.is_file() {
            return Some(cand);
        }
    }

    let mut kit_roots = Vec::new();
    if let Some(pf86) = env::var_os("ProgramFiles(x86)") {
        kit_roots.push(PathBuf::from(pf86).join("Windows Kits\\10\\bin"));
    }
    kit_roots.push(PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin"));

    let mut candidates = Vec::new();
    for root in kit_roots {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some(ver) = parse_sdk_version(name) else {
                continue;
            };
            let rc = path.join(arch).join("rc.exe");
            if rc.is_file() {
                candidates.push((ver, rc));
            }
        }
        if !candidates.is_empty() {
            break;
        }
    }

    candidates.sort_by_key(|(ver, _)| *ver);
    candidates.pop().map(|(_, rc)| rc)
}

fn compile_windows_resources(assets_dir: &Path, out_dir: &Path) {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let icon_ico = assets_dir.join("icon.ico");
    if !icon_ico.is_file() {
        println!(
            "cargo:warning=icon.ico not found at {}; skipping Windows resource compilation",
            icon_ico.display()
        );
        return;
    }

    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; skipping Windows icon/version resource");
        return;
    };

    let escaped_icon = icon_ico.to_string_lossy().replace('\\', "\\\\");
    let rc_content = format!(
        r#"1 ICON "{escaped_icon}"

1 VERSIONINFO
FILEVERSION 0,2,2,0
PRODUCTVERSION 0,2,2,0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "Sad_Seal\0"
            VALUE "FileDescription", "Fok desktop pet\0"
            VALUE "FileVersion", "0.2.2.0\0"
            VALUE "InternalName", "fok\0"
            VALUE "LegalCopyright", "Copyright (C) 2026 Sad_Seal\0"
            VALUE "OriginalFilename", "Fok.exe\0"
            VALUE "ProductName", "Fok\0"
            VALUE "ProductVersion", "0.2.2.0\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );

    let rc_path = out_dir.join("fok.rc");
    let res_path = out_dir.join("fok.res");
    write_if_changed(&rc_path, &rc_content);

    match Command::new(&rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(&rc_path)
        .status()
    {
        Ok(status) if status.success() && res_path.is_file() => {
            println!("cargo:rustc-link-arg-bin=fok={}", res_path.display());
        }
        Ok(status) => {
            println!("cargo:warning=rc.exe exited with {status}; skipping Windows resource");
        }
        Err(err) => {
            println!("cargo:warning=failed to run rc.exe: {err}");
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let assets_dir = normalize_path(&manifest_dir.join("../../assets"));

    generate_embedded_assets(&assets_dir, &out_dir);
    compile_windows_resources(&assets_dir, &out_dir);
}
