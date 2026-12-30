use crate::commands::*;
use std::{
    collections::BTreeSet,
    io::Read,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows::{
    core::{Interface, PCWSTR},
    Win32::{System::Com::*, UI::Shell::*},
};

fn executable(path: &Path) -> bool {
    path.is_absolute()
        && path
            .to_str()
            .is_some_and(|p| p.as_bytes().get(1) == Some(&b':'))
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        && path.is_file()
}
fn registry_apps(map: &mut Catalog) {
    use windows_sys::{core::w, Win32::System::Registry::*};
    unsafe {
        for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
                let mut key = null_mut();
                if RegOpenKeyExW(
                    root,
                    w!(r"Software\Microsoft\Windows\CurrentVersion\App Paths"),
                    0,
                    KEY_READ | view,
                    &mut key,
                ) != 0
                {
                    continue;
                }
                for index in 0..400 {
                    if map.len() >= 550 {
                        break;
                    }
                    let mut name = [0u16; 512];
                    let mut len = name.len() as u32;
                    if RegEnumKeyExW(
                        key,
                        index,
                        name.as_mut_ptr(),
                        &mut len,
                        null(),
                        null_mut(),
                        null_mut(),
                        null_mut(),
                    ) != 0
                    {
                        break;
                    }
                    let mut child = null_mut();
                    if RegOpenKeyExW(key, name.as_ptr(), 0, KEY_READ | view, &mut child) != 0 {
                        continue;
                    }
                    let mut value = [0u16; 4096];
                    let mut size = std::mem::size_of_val(&value) as u32;
                    let mut kind = 0;
                    let ok = RegQueryValueExW(
                        child,
                        null(),
                        null(),
                        &mut kind,
                        value.as_mut_ptr().cast(),
                        &mut size,
                    ) == 0;
                    RegCloseKey(child);
                    if !ok || kind != REG_SZ {
                        continue;
                    }
                    let end = value.iter().position(|x| *x == 0).unwrap_or(value.len());
                    let raw = String::from_utf16_lossy(&value[..end]);
                    let path = PathBuf::from(raw.trim().trim_matches('"'));
                    if executable(&path) {
                        let stem = String::from_utf16_lossy(&name[..len as usize]);
                        let label = Path::new(&stem)
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy();
                        app(map, &label, path);
                    }
                }
                RegCloseKey(key);
            }
        }
    }
}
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
    executable(&path).then_some(path)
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
    registry_apps(&mut map);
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
fn spawn(target: &Target) -> Result<std::process::Child, &'static str> {
    if !executable(&target.exe) {
        return Err("La aplicación descubierta ya no está disponible");
    }
    let mut cmd = std::process::Command::new(&target.exe);
    cmd.env_remove("OPENCODE_GO_API_KEY");
    if let Some(dir) = &target.profile {
        if !user_data(&target.exe).is_some_and(|p| p.join(dir).join("Preferences").is_file()) {
            return Err("Perfil no disponible");
        }
        cmd.arg(format!("--profile-directory={dir}"));
    }
    cmd.spawn().map_err(|_| "No se pudo iniciar la aplicación")
}
#[derive(Debug)]
pub struct LaunchEvidence {
    pub status: &'static str,
    pub detail: &'static str,
    pub pid: u32,
    pub window: Option<crate::vision::WindowToken>,
    pub window_verified: bool,
    pub profile_requested: bool,
}
impl LaunchEvidence {
    pub fn summary(&self, name: &str) -> String {
        let profile = if self.profile_requested {
            "; perfil específico no verificado"
        } else {
            ""
        };
        format!("{name}: {}{profile}", self.detail)
    }
}
/// An acknowledged spawn is not evidence that a UI opened. Compare Windows
/// observations before/after, then distinguish a process from a verified window.
pub fn launch_verified(
    target: &Target,
    cancel: &dyn Fn() -> bool,
) -> Result<LaunchEvidence, &'static str> {
    launch_with(target, cancel, || spawn(target))
}
fn launch_with(
    target: &Target,
    cancel: &dyn Fn() -> bool,
    spawn_child: impl FnOnce() -> Result<std::process::Child, &'static str>,
) -> Result<LaunchEvidence, &'static str> {
    use crate::vision::{process_identity, same_executable, windows, Window};
    let before: BTreeSet<_> = windows()
        .into_iter()
        .filter(|w| same_executable(&w.exe, &target.exe))
        .map(|w| w.token)
        .collect();
    let foreground = unsafe { Window::current().ok().map(|w| w.token) };
    if cancel() {
        return Err("Tarea cancelada");
    }
    let mut child = spawn_child()?;
    let pid = child.id();
    let evidence = |status, detail, window, verified| LaunchEvidence {
        status,
        detail,
        pid,
        window,
        window_verified: verified,
        profile_requested: target.profile.is_some(),
    };
    let start = Instant::now();
    let mut existing = None;
    let mut exit = None;
    while start.elapsed() < Duration::from_secs(4) {
        if cancel() {
            return Ok(evidence(
                "cancelled_after_dispatch",
                "inicio enviado; verificación cancelada",
                None,
                false,
            ));
        }
        for w in windows()
            .into_iter()
            .filter(|w| same_executable(&w.exe, &target.exe))
        {
            if !before.contains(&w.token) {
                return Ok(evidence(
                    "window_observed",
                    "ventana nueva observada en Windows",
                    Some(w.token),
                    true,
                ));
            }
            existing = Some(w.token);
            if unsafe {
                Window::current()
                    .ok()
                    .is_some_and(|current| current.token == w.token)
            } && foreground != Some(w.token)
            {
                return Ok(evidence(
                    "foreground_observed",
                    "ventana de la aplicación activada y observada",
                    Some(w.token),
                    true,
                ));
            }
        }
        exit = child.try_wait().ok().flatten();
        if exit.is_some_and(|s| !s.success()) && existing.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(120));
    }
    if let Some(w) = existing {
        return Ok(evidence(
            "already_visible",
            "ya había una ventana visible; no se observó una nueva",
            Some(w),
            false,
        ));
    }
    if process_identity(pid).is_some_and(|(exe, _)| same_executable(&exe, &target.exe))
        && child.try_wait().ok().flatten().is_none()
    {
        return Ok(evidence(
            "process_observed",
            "proceso iniciado; ventana no confirmada",
            None,
            false,
        ));
    }
    if exit.is_some_and(|s| !s.success()) {
        return Ok(evidence(
            "process_failed",
            "Windows devolvió un error al iniciar; sin ventana verificada",
            None,
            false,
        ));
    }
    Ok(evidence(
        "unverified",
        "solicitud de inicio enviada; Windows no confirmó una ventana",
        None,
        false,
    ))
}

/// CI-only native smoke: the child is exactly this Karu executable, with a
/// dedicated inert probe window; no third-party launch, microphone or Go.
pub fn agent_smoke() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let target = Target {
        exe: exe.clone(),
        profile: None,
    };
    let result = launch_with(&target, &|| false, || {
        std::process::Command::new(&exe)
            .arg("--agent-probe-window")
            .env_remove("OPENCODE_GO_API_KEY")
            .spawn()
            .map_err(|_| "No se pudo iniciar la ventana de prueba")
    });
    match result {
        Ok(result) if result.window_verified && result.status == "window_observed" => {
            let Some(token) = result.window else {
                return false;
            };
            // Only close the window owned by the specific harmless test child.
            if token.pid != result.pid {
                return false;
            }
            unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
                PostMessageW(token.hwnd as _, WM_CLOSE, 0, 0);
            }
            true
        }
        _ => false,
    }
}
pub fn probe_window() -> bool {
    use windows_sys::{
        core::w,
        Win32::{System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*},
    };
    unsafe {
        let h = CreateWindowExW(
            0,
            w!("STATIC"),
            w!("Karu inert native verification probe"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            100,
            100,
            240,
            100,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if h.is_null() {
            return false;
        }
        let start = Instant::now();
        let mut msg = MSG::default();
        while IsWindow(h) != 0 && start.elapsed() < Duration::from_secs(6) {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if IsWindow(h) != 0 {
            DestroyWindow(h);
        }
        true
    }
}
