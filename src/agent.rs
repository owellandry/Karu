//! Local policy/executor for Go. User input starts a task; model output is only
//! a proposal. Never run paths, arguments, shell commands or unreviewed UI actions.
use crate::{
    brain::{self, Action, Conversation, Step},
    commands::{self, AppIndex, Catalog, Target},
    discovery, go,
    memory::{AuditAction, AuditOutcome, Store},
    scope,
    task::{self, ToolResult},
    vision::{self, Frame, Window, WindowToken},
};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::SystemTime,
};
use windows::Win32::System::Com::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
type R<T> = Result<T, &'static str>;
pub static BUSY: AtomicBool = AtomicBool::new(false);
pub static STOP: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(0);
static CURRENT: AtomicU64 = AtomicU64::new(0);
static UPDATE: Mutex<Option<Update>> = Mutex::new(None);
#[derive(Debug)]
pub enum Update {
    Progress(String),
    Finished(Finished),
}
#[derive(Debug)]
pub struct Finished {
    pub display: String,
    pub completed: bool,
    pub speech: Option<String>,
}
impl Finished {
    fn failure(display: String) -> Self {
        Self {
            display,
            completed: false,
            speech: None,
        }
    }
}
fn audit(store: &mut Option<Store>, action: AuditAction, outcome: AuditOutcome) {
    if let Some(db) = store.as_mut() {
        let _ = db.audit(action, outcome);
    }
}
fn audit_action(action: &Action) -> Option<AuditAction> {
    match action {
        Action::OpenApp { .. } => Some(AuditAction::OpenApp),
        Action::FocusWindow { .. } => Some(AuditAction::FocusWindow),
        Action::InspectUi { .. } => Some(AuditAction::InspectUi),
        Action::Click { .. } | Action::ClickPoint { .. } => Some(AuditAction::Click),
        Action::Fill { .. } => Some(AuditAction::Fill),
        Action::Scroll { .. } => Some(AuditAction::Scroll),
        _ => None,
    }
}
pub fn take_update(id: u64) -> Option<Update> {
    if CURRENT.load(Ordering::Acquire) != id {
        return None;
    }
    UPDATE.lock().unwrap_or_else(|e| e.into_inner()).take()
}
fn publish(id: u64, update: Update) {
    if CURRENT.load(Ordering::Acquire) == id {
        *UPDATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(update);
    }
}
fn cancelled() -> bool {
    STOP.load(Ordering::Acquire)
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn confirm(text: &str) -> R<()> {
    if cancelled() {
        return Err("Tarea cancelada");
    }
    let answer = unsafe {
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            wide("Karu · Permiso de tarea").as_ptr(),
            MB_TOPMOST | MB_SETFOREGROUND | MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
        )
    };
    if cancelled() {
        Err("Tarea cancelada")
    } else if answer != IDYES {
        Err("Permiso rechazado")
    } else {
        Ok(())
    }
}
pub fn configured() -> bool {
    std::env::var("OPENCODE_GO_API_KEY")
        .ok()
        .is_some_and(|s| !s.trim().is_empty())
}
fn start_worker(f: impl FnOnce(u64) -> Finished + Send + 'static) -> R<u64> {
    if BUSY.swap(true, Ordering::AcqRel) {
        return Err("Ya hay una tarea en curso");
    }
    STOP.store(false, Ordering::Release);
    let id = NEXT.fetch_add(1, Ordering::AcqRel) + 1;
    CURRENT.store(id, Ordering::Release);
    publish(id, Update::Progress("Preparando tarea…".into()));
    if std::thread::Builder::new()
        .name("karu-agent".into())
        .spawn(move || {
            let result = f(id);
            publish(id, Update::Finished(result));
            BUSY.store(false, Ordering::Release);
        })
        .is_err()
    {
        BUSY.store(false, Ordering::Release);
        return Err("No se pudo iniciar la tarea");
    }
    Ok(id)
}
pub fn start_local(name: String, target: Target, record_audit: bool) -> R<u64> {
    start_worker(move |id| {
        let mut store = if record_audit {
            Store::open_default().ok()
        } else {
            None
        };
        publish(
            id,
            Update::Progress("Abriendo y verificando localmente…".into()),
        );
        match discovery::launch_verified(&target, &cancelled) {
            Ok(evidence) => {
                let observed = evidence.window_verified && !evidence.profile_requested;
                let display = evidence.summary(&name);
                audit(
                    &mut store,
                    AuditAction::OpenApp,
                    if cancelled() {
                        AuditOutcome::Cancelled
                    } else if observed {
                        AuditOutcome::Succeeded
                    } else {
                        AuditOutcome::Failed
                    },
                );
                Finished {
                    display: display.clone(),
                    completed: observed,
                    speech: Some(display),
                }
            }
            Err(msg) => {
                audit(
                    &mut store,
                    AuditAction::OpenApp,
                    if cancelled() {
                        AuditOutcome::Cancelled
                    } else {
                        AuditOutcome::Failed
                    },
                );
                Finished::failure(msg.into())
            }
        }
    })
}
pub fn start(
    goal: String,
    visual: bool,
    apps: Arc<Catalog>,
    context: String,
    record_audit: bool,
    basic: bool,
    selected: Option<WindowToken>,
) -> R<u64> {
    let key = std::env::var("OPENCODE_GO_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
        .ok_or("Falta OPENCODE_GO_API_KEY")?;
    let model = brain::configured_model()?;
    let conversation = Conversation::with_context(&goal, &model, visual, &context)?;
    start_worker(move |id| {
        let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
        if visual && !init {
            return Finished::failure("No se pudo iniciar la inspección de Windows".into());
        }
        let session = format!(
            "karu-{}-{}-{}",
            std::process::id(),
            id,
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let exact = commands::local(&apps, &goal).and_then(|v| v.clone());
        let mut native =
            NativeSession::new(AppIndex::new(&apps), exact, visual, selected, basic, goal);
        // Both transport and executor are synchronous in this same worker,
        // and borrow the local SQLite connection only for a minimized audit.
        let store = std::cell::RefCell::new(if record_audit {
            Store::open_default().ok()
        } else {
            None
        });
        let result = task::run(
            conversation,
            |body| {
                let result = go::send(&key, &session, body, &cancelled);
                audit(
                    &mut store.borrow_mut(),
                    AuditAction::ModelCall,
                    if cancelled() {
                        AuditOutcome::Cancelled
                    } else if result.is_ok() {
                        AuditOutcome::Succeeded
                    } else {
                        AuditOutcome::Failed
                    },
                );
                result
            },
            |action| {
                let result = native.call(action);
                if let Some(kind) = audit_action(action) {
                    let outcome = if cancelled() {
                        AuditOutcome::Cancelled
                    } else if result.data["reason"] == "Permiso rechazado" {
                        AuditOutcome::Denied
                    } else if result.data["ok"] == true
                        && result.data["status"] != "delivered_unverified"
                    {
                        AuditOutcome::Succeeded
                    } else {
                        AuditOutcome::Failed
                    };
                    audit(&mut store.borrow_mut(), kind, outcome);
                }
                result
            },
            cancelled,
            |msg| publish(id, Update::Progress(msg.into())),
        );
        if init {
            unsafe {
                CoUninitialize();
            }
        }
        match result {
            Ok(out) => {
                let display = out.display();
                let speech = if visual {
                    None
                } else if out.evidence.is_empty() {
                    Some(out.answer)
                } else {
                    Some(display.clone())
                };
                Finished {
                    display,
                    completed: true,
                    speech,
                }
            }
            Err(err) => Finished::failure(
                if err.message == "Tarea cancelada" && err.evidence.is_empty() {
                    "Tarea cancelada. Una acción ya enviada podría seguir en curso.".into()
                } else {
                    err.display()
                },
            ),
        }
    })
}
struct Inspected {
    window_id: String,
    window: Window,
    generation: u64,
    frame: Frame,
}
struct NativeSession {
    apps: AppIndex,
    exact: Option<Target>,
    disclosed_apps: BTreeSet<String>,
    windows: BTreeMap<WindowToken, String>,
    basic: bool,
    goal: String,
    profile_consent: bool,
    approved_windows: BTreeSet<WindowToken>,
    capture_grant: Option<(WindowToken, String)>,
    visual: bool,
    selected: Option<WindowToken>,
    frame: Option<Inspected>,
    next_frame: u64,
}
impl NativeSession {
    fn new(
        apps: AppIndex,
        exact: Option<Target>,
        visual: bool,
        selected: Option<WindowToken>,
        basic: bool,
        goal: String,
    ) -> Self {
        Self {
            apps,
            exact,
            disclosed_apps: BTreeSet::new(),
            windows: BTreeMap::new(),
            basic,
            goal,
            profile_consent: false,
            approved_windows: selected.into_iter().collect(),
            capture_grant: None,
            visual,
            selected,
            frame: None,
            next_frame: 0,
        }
    }
    fn window_id(&mut self, token: WindowToken) -> String {
        let next = self.windows.len() + 1;
        self.windows
            .entry(token)
            .or_insert_with(|| format!("win-{next}"))
            .clone()
    }
    fn window(&self, id: &str) -> R<Window> {
        let token = self
            .windows
            .iter()
            .find_map(|(token, key)| (key == id).then_some(*token))
            .ok_or("ID de ventana desconocido; usa list_windows")?;
        unsafe { Window::resolve(token) }
    }
    fn call(&mut self, action: &Action) -> ToolResult {
        if cancelled() {
            return ToolResult::failure("Tarea cancelada");
        }
        match self.execute(action) {
            Ok(r) => r,
            Err(msg) => ToolResult::failure(msg),
        }
    }
    fn execute(&mut self, action: &Action) -> R<ToolResult> {
        match action {
            Action::ListApps { query } => {
                if !self.basic {
                    return Err("Acceso básico Go desactivado: solicita permiso en Ajustes");
                }
                let list = self.apps.search(query);
                let explicit_profile = commands::normalize(&self.goal).contains("perfil")
                    && commands::normalize(query).contains("perfil")
                    && query.trim().len() > 8;
                if explicit_profile
                    && !self.profile_consent
                    && list.iter().any(|e| e.target.profile.is_some())
                {
                    confirm("¿Compartir con Go nombres de perfiles coincidentes con el perfil que solicitaste? Pueden incluir nombres personales; no se envían rutas.")?;
                    self.profile_consent = true;
                }
                let mut records = Vec::new();
                let mut bytes = 0;
                for entry in list {
                    if entry.target.profile.is_some() && !(explicit_profile && self.profile_consent)
                    {
                        continue;
                    }
                    let row = json!({"app_id":entry.id,"name":entry.name(),"aliases":entry.names.iter().take(4).collect::<Vec<_>>(),"is_profile":entry.target.profile.is_some()});
                    bytes += row.to_string().len() + 1;
                    if bytes > 20 * 1024 {
                        break;
                    }
                    self.disclosed_apps.insert(entry.id.clone());
                    records.push(row);
                }
                Ok(ToolResult::data(json!({"ok":true,"apps":records,
                    "scope":"dynamic_installed_catalog","count":records.len()})))
            }
            Action::OpenApp { app_id } => {
                self.frame = None;
                if !self.disclosed_apps.contains(app_id) {
                    return Err("ID de aplicación no revelado; usa list_apps");
                }
                let app = self.apps.get(app_id).ok_or("Aplicación desconocida")?;
                let name = app.name().to_owned();
                let target = app.target.clone();
                if scope::negated_launch(&self.goal) {
                    return Err("La petición indica que no se abra una aplicación");
                }
                // Ordinary open within a named task is already in the approved
                // basic scope. Ambiguous targets and sensitive launches stay reviewed.
                if scope::risky_app(&target)
                    || !(self.exact.as_ref() == Some(&target)
                        || self.basic && scope::named_target(&self.goal, &app.names))
                {
                    confirm(&format!(
                        "¿Abrir esta aplicación descubierta?\n\n{name}\n{}",
                        target.exe.display()
                    ))?;
                }
                let evidence = discovery::launch_verified(&target, &cancelled)?;
                let window_id = evidence.window.map(|w| {
                    self.approved_windows.insert(w);
                    self.window_id(w)
                });
                let fact = evidence.summary(&name);
                Ok(ToolResult::effect(
                    json!({
                        "ok":evidence.window_verified&&!evidence.profile_requested,
                        "status":evidence.status,"name":name,"window_id":window_id,
                        "window_verified":evidence.window_verified,
                        "profile_requested":evidence.profile_requested,"profile_verified":false,
                        "evidence":evidence.detail
                    }),
                    fact,
                ))
            }
            Action::ListWindows => {
                if !self.basic {
                    return Err("Acceso básico Go desactivado: configura permisos en Ajustes");
                }
                let mut list = Vec::new();
                for win in vision::windows().into_iter().take(40) {
                    let id = self.window_id(win.token);
                    list.push(json!({"window_id":id,"application":win.application(),
                        "selected_for_visual":self.selected==Some(win.token)}));
                }
                Ok(ToolResult::data(
                    json!({"ok":true,"windows":list,"titles_shared":false}),
                ))
            }
            Action::FocusWindow { window_id } => {
                self.frame = None;
                let win = self.window(window_id)?;
                if !self.approved_windows.contains(&win.token)
                    && !scope::named_target(&self.goal, &[win.application()])
                {
                    confirm(&format!(
                        "¿Activar esta ventana fuera del alcance inicial?\n\n{}",
                        win.title
                    ))?;
                }
                unsafe {
                    win.focus(&cancelled)?;
                }
                self.approved_windows.insert(win.token);
                let app = win.application();
                Ok(ToolResult::effect(
                    json!({"ok":true,"status":"foreground_observed","window_id":window_id,
                    "evidence":"GetForegroundWindow coincide con la identidad de la ventana"}),
                    format!("Ventana de {app} activada y observada"),
                ))
            }
            Action::InspectUi { window_id } => {
                if !self.visual {
                    return Err("Usa el modo visual autorizado con Ctrl+Alt+Espacio");
                }
                self.frame = None;
                let win = self.window(window_id)?;
                if !win.allows_ui_control() {
                    return Err("No se permite controlar intérpretes o terminales");
                }
                let notice = if self.selected == Some(win.token) {
                    "Ventana seleccionada"
                } else {
                    "Cambio de ventana seleccionada"
                };
                if self.capture_grant.as_ref() != Some(&(win.token, win.title.clone())) {
                    confirm(&format!("{notice}: «{}».\n\n¿Permitir capturas del área cliente y nombres visibles de controles de esta misma ventana y título durante esta tarea? Puede aparecer información privada; si cambia el título o ventana se pedirá permiso de nuevo. No se comparte audio.",win.title))?;
                    self.capture_grant = Some((win.token, win.title.clone()));
                }
                let resolved = unsafe { Window::resolve(win.token)? };
                if resolved.title != win.title {
                    return Err("Cambió el título de la ventana; vuelve a inspeccionarla");
                }
                let win = resolved;
                // The local permission dialog may have temporarily taken focus.
                // Restore only the exact explicitly authorized identity.
                if unsafe { GetForegroundWindow() } != win.h {
                    unsafe {
                        win.focus(&cancelled)?;
                    }
                }
                let frame = unsafe { Frame::capture(&win)? };
                if frame.sensitive {
                    return Err("Inspección bloqueada: la ventana contiene un campo de contraseña visible. No se comparte la captura.");
                }
                self.selected = Some(win.token);
                self.next_frame += 1;
                let generation = self.next_frame;
                let controls: Vec<_> = frame
                    .names
                    .iter()
                    .enumerate()
                    .take(60)
                    .map(|(i, name)| {
                        json!({
                            "control_id":format!("control-{generation}-{i}"),"name":name
                        })
                    })
                    .collect();
                let image = if frame.image.len() <= 1536 * 1024 {
                    Some(frame.image.clone())
                } else {
                    None
                };
                let size = frame.size;
                self.frame = Some(Inspected {
                    window_id: window_id.clone(),
                    window: win,
                    generation,
                    frame,
                });
                Ok(ToolResult {
                    data: json!({"ok":true,"window_id":window_id,"controls":controls,
                    "image_shared":image.is_some(),"size":{"width":size.0,"height":size.1},
                    "status":"observed"}),
                    image,
                    evidence: None,
                })
            }
            Action::Click {
                window_id,
                control_id,
            }
            | Action::Fill {
                window_id,
                control_id,
                ..
            } => {
                let inspected = self.take_frame(window_id)?;
                let index = inspected
                    .frame
                    .names
                    .iter()
                    .enumerate()
                    .take(60)
                    .find_map(|(i, _)| {
                        (format!("control-{}-{i}", inspected.generation) == *control_id)
                            .then_some(i)
                    })
                    .ok_or("Control desconocido u obsoleto; vuelve a inspeccionar")?;
                let label = &inspected.frame.names[index];
                let step = match action {
                    Action::Fill { text, .. } => {
                        if !crate::session::safe_context(text) {
                            return Err("No se permite escribir secretos o credenciales con Go.");
                        }
                        confirm(&format!(
                            "¿Escribir en «{}» de «{}»?\n\n{}",
                            label, inspected.window.title, text
                        ))?;
                        Step::Fill {
                            index,
                            text: text.clone(),
                        }
                    }
                    _ => {
                        if !scope::navigation_control(label) {
                            confirm(&format!(
                                "¿Activar «{}» en «{}»? La acción no es navegación inequívoca.",
                                label, inspected.window.title
                            ))?;
                        }
                        Step::Invoke { index }
                    }
                };
                if cancelled() {
                    return Err("Tarea cancelada");
                }
                unsafe {
                    if GetForegroundWindow() != inspected.window.h {
                        inspected.window.focus(&cancelled)?;
                    }
                    inspected.frame.act(&inspected.window, &step)?;
                }
                Ok(self.delivered("Control UI Automation"))
            }
            Action::ClickPoint { window_id, x, y } => {
                let inspected = self.take_frame(window_id)?;
                if *x >= inspected.frame.size.0 || *y >= inspected.frame.size.1 {
                    return Err("Punto fuera de la captura");
                }
                confirm(&format!(
                    "¿Pulsar ({x}, {y}) en la captura de «{}»?",
                    inspected.window.title
                ))?;
                if cancelled() {
                    return Err("Tarea cancelada");
                }
                unsafe {
                    if GetForegroundWindow() != inspected.window.h {
                        inspected.window.focus(&cancelled)?;
                    }
                    inspected
                        .frame
                        .act(&inspected.window, &Step::Click { x: *x, y: *y })?;
                }
                Ok(self.delivered("Clic enviado a la ventana"))
            }
            Action::Scroll { window_id, down } => {
                let inspected = self.take_frame(window_id)?;
                // Scrolling inside the explicitly inspected target is a low-risk
                // action in this task's visual scope, not a new permission.
                if cancelled() {
                    return Err("Tarea cancelada");
                }
                unsafe {
                    inspected
                        .frame
                        .act(&inspected.window, &Step::Scroll { down: *down })?;
                }
                Ok(self.delivered("Desplazamiento aceptado por UI Automation"))
            }
        }
    }
    fn take_frame(&mut self, id: &str) -> R<Inspected> {
        if !self.visual {
            return Err("Modo visual no autorizado");
        }
        let inspected = self.frame.take().ok_or("Falta una inspección reciente")?;
        if inspected.window_id != id
            || self.selected != Some(inspected.window.token)
            || !inspected.window.allows_ui_control()
        {
            return Err("Ventana o inspección obsoleta");
        }
        unsafe {
            inspected.window.check()?;
        }
        Ok(inspected)
    }
    fn delivered(&self, kind: &str) -> ToolResult {
        ToolResult::effect(
            json!({"ok":true,"status":"delivered_unverified",
            "evidence":"Windows aceptó la acción; su efecto aún requiere otra inspección",
            "requires_observation":true}),
            format!("{kind}; efecto no verificado"),
        )
    }
}
