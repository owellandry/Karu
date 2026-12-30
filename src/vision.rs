// Read one explicitly selected client area. Never fall back to a desktop capture.
use crate::brain::Step;

use std::{
    path::PathBuf,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows::{
    core::BSTR,
    Win32::{System::Com::*, UI::Accessibility::*},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    Storage::Xps::PrintWindow,
    System::Threading::{
        GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
type R<T> = Result<T, &'static str>;
const CHANGED: &str = "Cambió la ventana. Reintenta";
const FAILED: &str = "Control no disponible";
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WindowToken {
    pub hwnd: usize,
    pub pid: u32,
    pub created: u64,
}

pub struct Window {
    pub h: HWND,
    pub token: WindowToken,
    pub title: String,
    pub exe: PathBuf,
}
pub fn process_identity(pid: u32) -> Option<(PathBuf, u64)> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return None;
        }
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok = QueryFullProcessImageNameW(p, 0, path.as_mut_ptr(), &mut len) != 0
            && GetProcessTimes(p, &mut created, &mut exited, &mut kernel, &mut user) != 0;
        CloseHandle(p);
        if !ok {
            return None;
        }
        Some((
            PathBuf::from(String::from_utf16_lossy(&path[..len as usize])),
            (created.dwHighDateTime as u64) << 32 | created.dwLowDateTime as u64,
        ))
    }
}
pub fn same_executable(a: &std::path::Path, b: &std::path::Path) -> bool {
    fn normal(p: &std::path::Path) -> String {
        let path = p.canonicalize().unwrap_or_else(|_| p.to_owned());
        let s = path.to_string_lossy();
        s.trim_start_matches(r"\\?\").to_lowercase()
    }
    normal(a) == normal(b)
}
impl Window {
    pub unsafe fn from_hwnd(h: HWND) -> R<Self> {
        if h.is_null() || IsWindow(h) == 0 || IsWindowVisible(h) == 0 {
            return Err(CHANGED);
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return Err("Activa otra ventana primero");
        }
        let mut name = [0u16; 256];
        let n = GetWindowTextW(h, name.as_mut_ptr(), name.len() as i32);
        if n <= 0 {
            return Err("Ventana sin título disponible");
        }
        let (exe, created) = process_identity(pid).ok_or("Proceso de ventana no disponible")?;
        let title = String::from_utf16_lossy(&name[..n as usize])
            .chars()
            .filter(|c| !c.is_control())
            .take(160)
            .collect::<String>();
        Ok(Self {
            h,
            token: WindowToken {
                hwnd: h as usize,
                pid,
                created,
            },
            title,
            exe,
        })
    }
    pub unsafe fn current() -> R<Self> {
        let win = Self::from_hwnd(GetForegroundWindow())?;
        if IsIconic(win.h) != 0 {
            return Err("Activa otra ventana primero");
        }
        Ok(win)
    }
    pub unsafe fn resolve(token: WindowToken) -> R<Self> {
        let win = Self::from_hwnd(token.hwnd as HWND)?;
        if win.token != token {
            return Err(CHANGED);
        }
        Ok(win)
    }
    pub fn application(&self) -> String {
        self.exe
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .filter(|c| !c.is_control())
            .take(70)
            .collect()
    }
    pub fn allows_ui_control(&self) -> bool {
        !matches!(
            self.application().to_lowercase().as_str(),
            "cmd"
                | "powershell"
                | "pwsh"
                | "wscript"
                | "cscript"
                | "mshta"
                | "rundll32"
                | "regsvr32"
                | "regedit"
                | "wt"
                | "windowsterminal"
                | "conhost"
                | "bash"
                | "wsl"
                | "ssh"
                | "consent"
                | "credentialuibroker"
                | "logonui"
                | "taskmgr"
        )
    }
    pub unsafe fn check(&self) -> R<(i32, i32)> {
        let new = Self::current()?;
        let mut r = RECT::default();
        if new.title != self.title
            || new.token != self.token
            || GetClientRect(self.h, &mut r) == 0
            || r.right <= 0
            || r.bottom <= 0
        {
            return Err(CHANGED);
        }
        Ok((r.right, r.bottom))
    }
    pub unsafe fn focus(&self, cancel: &dyn Fn() -> bool) -> R<()> {
        Self::resolve(self.token)?;
        if cancel() {
            return Err("Tarea cancelada");
        }
        if IsIconic(self.h) != 0 {
            ShowWindow(self.h, SW_RESTORE);
        }
        SetForegroundWindow(self.h);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(800) {
            if cancel() {
                return Err("Tarea cancelada");
            }
            if GetForegroundWindow() == self.h && Self::resolve(self.token).is_ok() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        Err("Windows no concedió el foco; activa la ventana manualmente")
    }
}
/// Only visible, titled top-level windows with a verifiable owning process.
/// No content, screenshot or title is sent by this enumeration itself.
pub fn windows() -> Vec<Window> {
    unsafe extern "system" fn collect(h: HWND, l: LPARAM) -> windows_sys::core::BOOL {
        let out = &mut *(l as *mut Vec<Window>);
        if out.len() >= 80 {
            return 0;
        }
        if let Ok(w) = Window::from_hwnd(h) {
            out.push(w);
        }
        1
    }
    let mut out = Vec::new();
    unsafe {
        EnumWindows(Some(collect), (&mut out as *mut Vec<Window>) as LPARAM);
    }
    out
}
pub struct Frame {
    pub image: String,
    pub size: (u32, u32),
    original: (i32, i32),
    pub names: Vec<String>,
    pub sensitive: bool,
    items: Vec<IUIAutomationElement>,
    scroll: Option<IUIAutomationScrollPattern>,
}
unsafe fn snapshot(h: HWND, w: i32, hgt: i32) -> R<(String, (u32, u32))> {
    crate::frame::dimensions(w, hgt)?;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: w,
            biHeight: -hgt,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        return Err(FAILED);
    }
    let mut p = null_mut();
    let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut p, null_mut(), 0);
    if bmp.is_null() {
        DeleteDC(dc);
        return Err(FAILED);
    }
    let old = SelectObject(dc, bmp);
    std::ptr::write_bytes(p.cast::<u8>(), 0, (w * hgt * 4) as usize);
    let ok = PrintWindow(h, dc, 3) != 0;
    GdiFlush();
    let result = if ok {
        crate::frame::encode(
            std::slice::from_raw_parts(p.cast::<u8>(), (w * hgt * 4) as usize),
            w,
            hgt,
        )
    } else {
        Err("Sin captura")
    };
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    result
}
impl Frame {
    pub unsafe fn capture(win: &Window) -> R<Self> {
        let (w, h) = win.check()?;
        let (image, size) = snapshot(win.h, w, h)?;
        let mut frame = Self {
            image,
            size,
            original: (w, h),
            names: vec![],
            sensitive: false,
            items: vec![],
            scroll: None,
        };
        let _ = frame.controls(win);
        win.check()?;
        Ok(frame)
    }
    unsafe fn controls(&mut self, win: &Window) -> windows::core::Result<()> {
        let api: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let walker = api.ControlViewWalker()?;
        let root = api.ElementFromHandle(windows::Win32::Foundation::HWND(win.h))?;
        let mut pending = vec![root];
        for _ in 0..120 {
            let Some(node) = pending.pop() else { break };
            if node.CurrentIsPassword().is_ok_and(|v| v.as_bool())
                && node.CurrentIsOffscreen().is_ok_and(|v| !v.as_bool())
            {
                self.sensitive = true;
            }
            if node.CurrentIsPassword().is_ok_and(|v| !v.as_bool())
                && node.CurrentIsOffscreen().is_ok_and(|v| !v.as_bool())
            {
                let kind = node.CurrentControlType().unwrap_or_default();
                if kind != UIA_EditControlTypeId {
                    if let Ok(name) = node.CurrentName() {
                        let s: String = name
                            .to_string()
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(70)
                            .collect();
                        if !s.is_empty() {
                            self.names.push(s);
                            self.items.push(node.clone());
                        }
                    }
                } else {
                    self.names.push("Campo de texto".into());
                    self.items.push(node.clone());
                }
                if self.scroll.is_none() {
                    self.scroll = node.GetCurrentPatternAs(UIA_ScrollPatternId).ok();
                }
            }
            if crate::agent::STOP.load(std::sync::atomic::Ordering::Acquire) {
                break;
            }
            let mut child = walker.GetFirstChildElement(&node);
            while let Ok(el) = child {
                if pending.len() >= 120 {
                    break;
                }
                child = walker.GetNextSiblingElement(&el);
                pending.push(el);
            }
        }
        Ok(())
    }
    pub unsafe fn act(&self, win: &Window, step: &Step) -> R<()> {
        if win.check()? != self.original {
            return Err(CHANGED);
        }
        match step {
            Step::Invoke { index } | Step::Fill { index, .. } => {
                let node = self.items.get(*index).ok_or(FAILED)?;
                if !node
                    .CurrentProcessId()
                    .is_ok_and(|pid| pid as u32 == win.token.pid)
                    || !node.CurrentIsPassword().is_ok_and(|v| !v.as_bool())
                    || !node.CurrentIsOffscreen().is_ok_and(|v| !v.as_bool())
                {
                    return Err(FAILED);
                }
                if let Step::Fill { text, .. } = step {
                    let v: IUIAutomationValuePattern = node
                        .GetCurrentPatternAs(UIA_ValuePatternId)
                        .map_err(|_| FAILED)?;
                    v.SetValue(&BSTR::from(text.as_str())).map_err(|_| FAILED)
                } else {
                    let v: IUIAutomationInvokePattern = node
                        .GetCurrentPatternAs(UIA_InvokePatternId)
                        .map_err(|_| FAILED)?;
                    v.Invoke().map_err(|_| FAILED)
                }
            }
            Step::Scroll { down } => self
                .scroll
                .as_ref()
                .ok_or(FAILED)?
                .Scroll(
                    ScrollAmount_NoAmount,
                    if *down {
                        ScrollAmount_LargeIncrement
                    } else {
                        ScrollAmount_LargeDecrement
                    },
                )
                .map_err(|_| FAILED),
            Step::Click { x, y } => {
                if *x >= self.size.0 || *y >= self.size.1 {
                    return Err(FAILED);
                }
                // Do not click on an image that has changed while the user reviewed it.
                let (now, _) = snapshot(win.h, self.original.0, self.original.1)?;
                if now != self.image
                    || crate::agent::STOP.load(std::sync::atomic::Ordering::Acquire)
                {
                    return Err(CHANGED);
                }
                let mut p = POINT {
                    x: (x * self.original.0 as u32 / self.size.0) as _,
                    y: (y * self.original.1 as u32 / self.size.1) as _,
                };
                if ClientToScreen(win.h, &mut p) == 0
                    || GetAncestor(WindowFromPoint(p), GA_ROOT) != win.h
                    || SetCursorPos(p.x, p.y) == 0
                {
                    return Err(CHANGED);
                }
                let mut at = POINT::default();
                if GetCursorPos(&mut at) == 0
                    || p.x != at.x
                    || p.y != at.y
                    || GetAncestor(WindowFromPoint(at), GA_ROOT) != win.h
                    || win.check()? != self.original
                {
                    return Err(CHANGED);
                }
                let inputs = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP].map(|flags| INPUT {
                    r#type: INPUT_MOUSE,
                    Anonymous: INPUT_0 {
                        mi: MOUSEINPUT {
                            dwFlags: flags,
                            ..Default::default()
                        },
                    },
                });
                if SendInput(2, inputs.as_ptr(), size_of::<INPUT>() as _) != 2 {
                    return Err(FAILED);
                }
                Ok(())
            }
        }
    }
}
