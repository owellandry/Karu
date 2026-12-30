use crate::commands::*;
use std::{
    collections::BTreeSet,
    io::Read,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows::{
    core::{Interface, PCWSTR},
    Win32::{System::Com::*, UI::Shell::*},
};

unsafe fn shortcut(path: &Path) -> Option<PathBuf> {
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
    let file: IPersistFile = link.cast().ok()?;
    let name: Vec<u16> = path.to_str()?.encode_utf16().chain([0]).collect();
    file.Load(PCWSTR(name.as_ptr()), STGM_READ).ok()?;
    let mut buf = [0; 2048];
    link.GetArguments(&mut buf).ok()?;
    if buf[0] != 0 {
        return None;
    }
    link.GetPath(&mut buf, null_mut(), 0).ok()?;
    let path = PathBuf::from(String::from_utf16(&buf[..buf.iter().position(|x| *x == 0)?]).ok()?);
    (path.is_absolute()
        && path.to_str()?.as_bytes().get(1) == Some(&b':')
        && path.extension()?.eq_ignore_ascii_case("exe")
        && path.is_file())
    .then_some(path)
}
fn scan(dir: &Path, depth: u8, map: &mut Catalog) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = dir.read_dir() else { return };
    for f in entries.flatten().take(1000) {
        if map.len() >= 550 {
            break;
        }
        let Ok(kind) = f.file_type() else { continue };
        let path = f.path();
        if kind.is_dir() {
            scan(&path, depth - 1, map)
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("lnk"))
        {
            if let Some(exe) = unsafe { shortcut(&path) } {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                app(map, &name, exe);
            }
        }
    }
}
// Chromium family layout, derived from the discovered installation directory.
fn user_data(exe: &Path) -> Option<PathBuf> {
    let folder = exe.parent()?;
    if !folder.file_name()?.eq_ignore_ascii_case("Application") {
        return None;
    }
    let product = folder.parent()?;
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(
        root.join(product.parent()?.file_name()?)
            .join(product.file_name()?)
            .join("User Data"),
    )
}
pub fn discover() -> Catalog {
    let mut map = Catalog::new();
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return map;
        }
        for var in ["ProgramData", "APPDATA"] {
            if let Some(base) = std::env::var_os(var) {
                scan(
                    &PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"),
                    6,
                    &mut map,
                )
            }
        }
        CoUninitialize();
    }
    let files: BTreeSet<_> = map.values().flatten().map(|a| a.exe.clone()).collect();
    for exe in files {
        let Some(root) = user_data(&exe) else {
            continue;
        };
        if let Ok(f) = std::fs::File::open(root.join("Local State")) {
            let mut data = vec![];
            if f.take(8 * 1024 * 1024).read_to_end(&mut data).is_ok() {
                profiles(&mut map, &exe, &data)
            }
        }
    }
    map
}
pub fn launch(target: &Target) -> Result<(), &'static str> {
    let mut cmd = std::process::Command::new(&target.exe);
    cmd.env_remove("OPENCODE_GO_API_KEY");
    if let Some(dir) = &target.profile {
        if !user_data(&target.exe).is_some_and(|p| p.join(dir).join("Preferences").is_file()) {
            return Err("Perfil no disponible");
        }
        cmd.arg(format!("--profile-directory={dir}"));
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|_| "No se pudo abrir la aplicación")
}
