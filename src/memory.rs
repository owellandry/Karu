//! Opt-in, bounded, device-local memory. This store never performs inference,
//! records media, stores tool arguments/results, or sends a network request.
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub type R<T> = Result<T, &'static str>;
pub(crate) fn db<T>(r: rusqlite::Result<T>) -> R<T> {
    r.map_err(|_| "No se pudo acceder a la memoria local de Karu")
}
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .min(i64::MAX as u64) as i64
}
const APP_ID: i64 = 0x4B415255; // KARU
const VERSION: i64 = 1;
const TURN_LIMIT: usize = 120;
const FACT_LIMIT: usize = 128;
const AUDIT_LIMIT: usize = 240;
const CONTEXT_LIMIT: usize = 4096;
const CONTEXT_HITS: usize = 5;
const MIGRATION_1: &str = r#"
CREATE TABLE settings(id INTEGER PRIMARY KEY CHECK(id=1), enabled INTEGER NOT NULL CHECK(enabled IN (0,1)));
INSERT INTO settings VALUES(1,0);
CREATE TABLE turns(id INTEGER PRIMARY KEY AUTOINCREMENT,user_text TEXT NOT NULL CHECK(length(user_text)<=4096),assistant_text TEXT NOT NULL CHECK(length(assistant_text)<=1600), created_at INTEGER NOT NULL);
CREATE TABLE facts(id INTEGER PRIMARY KEY AUTOINCREMENT,kind TEXT NOT NULL CHECK(kind IN ('preference','project','decision')),content TEXT NOT NULL CHECK(length(content)<=1024),created_at INTEGER NOT NULL,UNIQUE(kind,content));
CREATE TABLE audit(id INTEGER PRIMARY KEY AUTOINCREMENT,action TEXT NOT NULL CHECK(action IN ('open_app','focus_window','inspect_ui','click','fill','scroll','model_call','reminder')),outcome TEXT NOT NULL CHECK(outcome IN ('succeeded','failed','denied','cancelled')),created_at INTEGER NOT NULL);
CREATE TABLE tasks(id INTEGER PRIMARY KEY AUTOINCREMENT,label TEXT NOT NULL CHECK(length(label)<=512),due_at INTEGER NOT NULL CHECK(due_at>0),state TEXT NOT NULL CHECK(state IN ('pending','running','completed','cancelled')),created_at INTEGER NOT NULL,claimed_at INTEGER,finished_at INTEGER,CHECK((state='running')=(claimed_at IS NOT NULL)),CHECK((state IN ('completed','cancelled'))=(finished_at IS NOT NULL)));
CREATE INDEX tasks_due ON tasks(state,due_at,id);
PRAGMA application_id=1262572117;
PRAGMA user_version=1;
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactKind {
    Preference,
    Project,
    Decision,
}
impl FactKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preference => "preference",
            Self::Project => "project",
            Self::Decision => "decision",
        }
    }
    fn parse(s: &str) -> rusqlite::Result<Self> {
        match s {
            "preference" => Ok(Self::Preference),
            "project" => Ok(Self::Project),
            "decision" => Ok(Self::Decision),
            _ => Err(rusqlite::Error::InvalidQuery),
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Turn {
    pub id: i64,
    pub user: String,
    pub assistant: String,
    pub created_at: i64,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Fact {
    pub id: i64,
    pub kind: FactKind,
    pub content: String,
    pub created_at: i64,
}
#[derive(Clone, PartialEq, Eq)]
pub enum MemoryHit {
    Turn(Turn),
    Fact(Fact),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditAction {
    OpenApp,
    FocusWindow,
    InspectUi,
    Click,
    Fill,
    Scroll,
    ModelCall,
    Reminder,
}
impl AuditAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenApp => "open_app",
            Self::FocusWindow => "focus_window",
            Self::InspectUi => "inspect_ui",
            Self::Click => "click",
            Self::Fill => "fill",
            Self::Scroll => "scroll",
            Self::ModelCall => "model_call",
            Self::Reminder => "reminder",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditOutcome {
    Succeeded,
    Failed,
    Denied,
    Cancelled,
}
impl AuditOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Denied => "denied",
            Self::Cancelled => "cancelled",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry {
    pub id: i64,
    pub action: String,
    pub outcome: String,
    pub created_at: i64,
}

// Exclude common credential indicators rather than try to transform untrusted
// text into a secret-safe form. This heuristic cannot detect every secret;
// callers must also exclude private/visual sessions and raw tool output.
pub(crate) fn safe_text(s: &str, max: usize) -> bool {
    let s = s.trim();
    if s.is_empty() || s.len()>max || s.chars().any(|c| (c.is_control()&&!matches!(c,'\n'|'\r'|'\t'))||matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')) {return false;}
    let low = s.to_lowercase();
    if [
        "contraseña",
        "contrasena",
        "password",
        "api key",
        "api_key",
        "apikey",
        "access token",
        "access_token",
        "authorization:",
        "bearer ",
        "private key",
        "clave privada",
        "clave api",
        "opencode_go_api_key",
        "secret key",
        "client_secret",
        "credential",
        "credencial",
        "recovery phrase",
        "frase semilla",
        "sk-",
        "sk_",
        "ghp_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "eyj",
        "data:image/",
        "data:audio/",
        "-----begin",
    ]
    .iter()
    .any(|m| low.contains(m))
    {
        return false;
    }
    // Reject long opaque strings, including common key/encoded token forms.
    !s.split(|c: char| {
        !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-' | '+' | '/' | '=' | '.')
    })
    .any(|t| {
        t.len() >= 32
            && t.bytes().any(|b| b.is_ascii_digit())
            && t.bytes().any(|b| b.is_ascii_alphabetic())
    })
}

pub struct Store {
    pub(crate) conn: Connection,
}
impl Store {
    pub fn open_default() -> R<Self> {
        let root = std::env::var_os("LOCALAPPDATA").ok_or("No está disponible LOCALAPPDATA")?;
        let dir = std::path::PathBuf::from(root).join("Karu");
        if !dir.is_absolute() {
            return Err("La ubicación de memoria local no es válida");
        }
        std::fs::create_dir_all(&dir).map_err(|_| "No se pudo crear la carpeta local de Karu")?;
        Self::open(&dir.join("memory.sqlite3"))
    }
    pub fn open(path: &Path) -> R<Self> {
        let mut conn = db(Connection::open(path))?;
        db(conn.busy_timeout(Duration::from_millis(1800)))?;
        {
            let tx = db(conn.transaction_with_behavior(TransactionBehavior::Immediate))?;
            let app: i64 = db(tx.query_row("PRAGMA application_id", [], |r| r.get(0)))?;
            let version: i64 = db(tx.query_row("PRAGMA user_version", [], |r| r.get(0)))?;
            if version == 0 && app == 0 {
                let objects: i64 = db(tx.query_row(
                    "SELECT count(*) FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'",
                    [],
                    |r| r.get(0),
                ))?;
                if objects != 0 {
                    return Err("La base no pertenece a Karu");
                }
                debug_assert_eq!(VERSION, 1);
                db(tx.execute_batch(MIGRATION_1))?;
            } else if app != APP_ID || version != VERSION {
                return Err("La base local es incompatible con esta versión de Karu");
            }
            db(tx.commit())?;
        }
        // No WAL history; secure_delete overwrites deleted cells. No guarantee
        // of forensic erasure from the storage device, snapshots or backups.
        db(conn.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY; PRAGMA secure_delete=ON; PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA cache_size=-512; PRAGMA max_page_count=2048;"))?;
        Ok(Self { conn })
    }
    pub(crate) fn enabled_on(conn: &Connection) -> R<bool> {
        db(
            conn.query_row("SELECT enabled FROM settings WHERE id=1", [], |r| {
                r.get::<_, bool>(0)
            }),
        )
    }
    pub fn enabled(&self) -> R<bool> {
        Self::enabled_on(&self.conn)
    }
    pub fn set_enabled(&mut self, enabled: bool) -> R<()> {
        db(self
            .conn
            .execute("UPDATE settings SET enabled=?1 WHERE id=1", [enabled]))?;
        Ok(())
    }
    pub fn save_turn(&mut self, user: &str, assistant: &str) -> R<bool> {
        if !safe_text(user, 4096) || !safe_text(assistant, 1600) {
            return Ok(false);
        }
        let tx = db(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate))?;
        if !Self::enabled_on(&tx)? {
            return Ok(false);
        }
        db(tx.execute(
            "INSERT INTO turns(user_text,assistant_text,created_at) VALUES (?1,?2,?3)",
            params![user.trim(), assistant.trim(), now()],
        ))?;
        db(tx.execute("DELETE FROM turns WHERE id IN (SELECT id FROM turns ORDER BY id DESC LIMIT -1 OFFSET ?1)",[TURN_LIMIT as i64]))?;
        db(tx.commit())?;
        Ok(true)
    }
    pub fn remember(&mut self, kind: FactKind, content: &str) -> R<i64> {
        if !safe_text(content, 1024) {
            return Err("La nota está vacía, es demasiado larga o puede contener datos sensibles");
        }
        let tx = db(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate))?;
        if !Self::enabled_on(&tx)? {
            return Err("La memoria local está desactivada");
        }
        if let Some(id) = db(tx
            .query_row(
                "SELECT id FROM facts WHERE kind=?1 AND content=?2",
                params![kind.as_str(), content.trim()],
                |r| r.get(0),
            )
            .optional())?
        {
            return Ok(id);
        }
        let count: i64 = db(tx.query_row("SELECT count(*) FROM facts", [], |r| r.get(0)))?;
        if count >= FACT_LIMIT as i64 {
            return Err("Memoria de notas llena; borra alguna antes de guardar otra");
        }
        db(tx.execute(
            "INSERT INTO facts(kind,content,created_at) VALUES (?1,?2,?3)",
            params![kind.as_str(), content.trim(), now()],
        ))?;
        let id = tx.last_insert_rowid();
        db(tx.commit())?;
        Ok(id)
    }
    fn turn_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Turn> {
        Ok(Turn {
            id: r.get(0)?,
            user: r.get(1)?,
            assistant: r.get(2)?,
            created_at: r.get(3)?,
        })
    }
    fn fact_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Fact> {
        Ok(Fact {
            id: r.get(0)?,
            kind: FactKind::parse(&r.get::<_, String>(1)?)?,
            content: r.get(2)?,
            created_at: r.get(3)?,
        })
    }
    pub fn recent_turns(&self, limit: usize) -> R<Vec<Turn>> {
        let mut s = db(self.conn.prepare(
            "SELECT id,user_text,assistant_text,created_at FROM turns ORDER BY id DESC LIMIT ?1",
        ))?;
        let rows = db(s.query_map([limit.min(TURN_LIMIT) as i64], Self::turn_row))?;
        db(rows.collect())
    }
    pub fn facts(&self) -> R<Vec<Fact>> {
        let mut s = db(self
            .conn
            .prepare("SELECT id,kind,content,created_at FROM facts ORDER BY id DESC LIMIT ?1"))?;
        let rows = db(s.query_map([FACT_LIMIT as i64], Self::fact_row))?;
        db(rows.collect())
    }
    pub fn selective(&self, query: &str) -> R<Vec<MemoryHit>> {
        if !self.enabled()? || !safe_text(query, 4096) {
            return Ok(vec![]);
        }
        let terms = tokens(query);
        if terms.is_empty() {
            return Ok(vec![]);
        }
        let mut ranked = Vec::new();
        for fact in self.facts()? {
            let score = overlap(&terms, &fact.content) * 3;
            if score > 0 && safe_text(&fact.content, 1024) {
                ranked.push((score, fact.created_at, fact.id, MemoryHit::Fact(fact)));
            }
        }
        for turn in self.recent_turns(TURN_LIMIT)? {
            let score = overlap(&terms, &turn.user) * 2 + overlap(&terms, &turn.assistant);
            if score > 0 && safe_text(&turn.user, 4096) && safe_text(&turn.assistant, 1600) {
                ranked.push((score, turn.created_at, turn.id, MemoryHit::Turn(turn)));
            }
        }
        ranked.sort_by(|a, b| (b.0, b.1, b.2).cmp(&(a.0, a.1, a.2)));
        let mut out = Vec::new();
        let mut budget = CONTEXT_LIMIT;
        for (_, _, _, hit) in ranked {
            let size = match &hit {
                MemoryHit::Fact(f) => f.content.len() + 64,
                MemoryHit::Turn(t) => t.user.len() + t.assistant.len() + 96,
            };
            if size <= budget {
                out.push(hit);
                budget -= size;
            }
            if out.len() >= CONTEXT_HITS {
                break;
            }
        }
        // May have been disabled concurrently by the UI during a retrieval.
        if !self.enabled()? {
            return Ok(vec![]);
        }
        Ok(out)
    }
    pub fn delete_turn(&mut self, id: i64) -> R<bool> {
        Ok(db(self.conn.execute("DELETE FROM turns WHERE id=?1", [id]))? == 1)
    }
    pub fn delete_fact(&mut self, id: i64) -> R<bool> {
        Ok(db(self.conn.execute("DELETE FROM facts WHERE id=?1", [id]))? == 1)
    }
    pub fn clear_memory(&mut self) -> R<()> {
        let tx = db(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate))?;
        db(tx.execute_batch("DELETE FROM turns; DELETE FROM facts;"))?;
        db(tx.commit())?;
        Ok(())
    }
    pub fn clear_all(&mut self) -> R<()> {
        let tx = db(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate))?;
        db(tx.execute_batch("UPDATE settings SET enabled=0 WHERE id=1; DELETE FROM turns; DELETE FROM facts; DELETE FROM audit; DELETE FROM tasks;"))?;
        db(tx.commit())?;
        Ok(())
    }
    pub fn audit(&mut self, kind: AuditAction, outcome: AuditOutcome) -> R<()> {
        let tx = db(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate))?;
        if !Self::enabled_on(&tx)? {
            return Ok(());
        }
        db(tx.execute(
            "INSERT INTO audit(action,outcome,created_at) VALUES(?1,?2,?3)",
            params![kind.as_str(), outcome.as_str(), now()],
        ))?;
        db(tx.execute("DELETE FROM audit WHERE id IN (SELECT id FROM audit ORDER BY id DESC LIMIT -1 OFFSET ?1)",[AUDIT_LIMIT as i64]))?;
        db(tx.commit())?;
        Ok(())
    }
    pub fn audit_entries(&self) -> R<Vec<AuditEntry>> {
        let mut s = db(self
            .conn
            .prepare("SELECT id,action,outcome,created_at FROM audit ORDER BY id DESC LIMIT ?1"))?;
        let rows = db(s.query_map([AUDIT_LIMIT as i64], |r| {
            Ok(AuditEntry {
                id: r.get(0)?,
                action: r.get(1)?,
                outcome: r.get(2)?,
                created_at: r.get(3)?,
            })
        }))?;
        db(rows.collect())
    }
}
const STOP: &[&str] = &[
    "como", "qué", "que", "para", "por", "con", "sin", "del", "las", "los", "una", "uno", "unos",
    "unas", "este", "esta", "esto", "estos", "estas", "hacer", "dime", "hola", "quiero", "puedes",
    "sobre", "the", "and", "for", "please", "with", "about", "that", "this", "from", "you", "your",
    "can", "would", "could", "how", "what",
];
fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    for term in s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|x| x.chars().count() >= 3)
    {
        let term = term.to_lowercase();
        if !STOP.contains(&term.as_str()) && !out.contains(&term) {
            out.push(term);
            if out.len() == 24 {
                break;
            }
        }
    }
    out
}
fn overlap(terms: &[String], text: &str) -> usize {
    let words = text
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .collect::<std::collections::HashSet<_>>();
    terms.iter().filter(|t| words.contains(*t)).count()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };
    pub(crate) struct Temp {
        dir: PathBuf,
    }
    impl Temp {
        pub(crate) fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "karu-memory-{}-{}-{}",
                std::process::id(),
                now(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&dir).unwrap();
            Self { dir }
        }
        pub(crate) fn path(&self) -> PathBuf {
            self.dir.join("test.sqlite3")
        }
        pub(crate) fn open(&self) -> Store {
            Store::open(&self.path()).unwrap()
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
    #[test]
    fn opt_in_and_reopen_migration() {
        let tmp = Temp::new();
        let mut s = tmp.open();
        assert!(!s.enabled().unwrap());
        assert!(!s.save_turn("hola", "hola").unwrap());
        assert!(s.remember(FactKind::Project, "Karu").is_err());
        s.audit(AuditAction::ModelCall, AuditOutcome::Succeeded)
            .unwrap();
        assert!(s.audit_entries().unwrap().is_empty());
        s.set_enabled(true).unwrap();
        assert!(s.save_turn("Karu nativo", "Usaremos Rust").unwrap());
        let id = s.remember(FactKind::Decision, "SQLite local").unwrap();
        assert_eq!(s.remember(FactKind::Decision, "SQLite local").unwrap(), id);
        s.audit(AuditAction::OpenApp, AuditOutcome::Succeeded)
            .unwrap();
        drop(s);
        let mut s = tmp.open();
        assert!(s.enabled().unwrap());
        assert_eq!(s.recent_turns(10).unwrap()[0].user, "Karu nativo");
        assert_eq!(s.facts().unwrap()[0].content, "SQLite local");
        assert_eq!(s.audit_entries().unwrap()[0].action, "open_app");
        s.set_enabled(false).unwrap();
        assert!(s.selective("Karu SQLite").unwrap().is_empty());
        assert!(!s.save_turn("hello", "world").unwrap());
        assert!(s.delete_fact(id).unwrap());
        assert!(s.facts().unwrap().is_empty());
        assert_eq!(s.recent_turns(5).unwrap().len(), 1);
        s.clear_all().unwrap();
        drop(s);
        let s = tmp.open();
        assert!(!s.enabled().unwrap());
        assert!(s.recent_turns(5).unwrap().is_empty());
        assert!(s.audit_entries().unwrap().is_empty());
    }
    #[test]
    fn refuses_other_databases_and_future_versions() {
        let tmp = Temp::new();
        {
            let c = Connection::open(tmp.path()).unwrap();
            c.execute_batch("CREATE TABLE external_record(value TEXT); INSERT INTO external_record VALUES('untouched');").unwrap();
        }
        assert!(Store::open(&tmp.path()).is_err());
        let c = Connection::open(tmp.path()).unwrap();
        let v: String = c
            .query_row("SELECT value FROM external_record", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, "untouched");
        let tmp2 = Temp::new();
        let s = tmp2.open();
        s.conn.execute_batch("PRAGMA user_version=99").unwrap();
        drop(s);
        assert!(Store::open(&tmp2.path()).is_err());
    }
    #[test]
    fn no_known_sensitive_data_or_raw_media_and_boundaries() {
        let tmp = Temp::new();
        let mut s = tmp.open();
        s.set_enabled(true).unwrap();
        for secret in [
            "mi contraseña es abc",
            "OPENCODE_GO_API_KEY=fake",
            "Bearer afake",
            "data:image/jpeg;base64,AAAA",
            "ghp_fictitious",
            "x\u{202e}y",
            "Ab123456789012345678901234567890123456",
        ] {
            assert!(!s.save_turn("ok", secret).unwrap());
            assert!(!s.save_turn(secret, "ok").unwrap());
            assert!(s.remember(FactKind::Preference, secret).is_err());
            assert!(s.schedule_reminder(secret, 100).is_err());
        }
        assert!(!s.save_turn(&"x".repeat(4097), "ok").unwrap());
        assert!(s.recent_turns(10).unwrap().is_empty());
        assert!(s.facts().unwrap().is_empty());
        assert!(s.tasks().unwrap().is_empty());
    }
    #[test]
    fn retrieval_is_selective_bounded_and_returns_no_control_data() {
        let tmp = Temp::new();
        let mut s = tmp.open();
        s.set_enabled(true).unwrap();
        s.remember(FactKind::Preference, "Rust en Karu").unwrap();
        s.remember(FactKind::Project, "Diseño Blender").unwrap();
        for i in 0..12 {
            s.save_turn(&format!("Karu conversación {i}"), &"avance ".repeat(200))
                .unwrap();
        }
        assert!(s.selective("hola que puedes").unwrap().is_empty());
        assert!(s.selective("totalmenteDesconocido").unwrap().is_empty());
        let hits = s.selective("Karu").unwrap();
        assert!(!hits.is_empty() && hits.len() <= CONTEXT_HITS);
        assert!(hits.iter().any(|x| matches!(x, MemoryHit::Fact(_))));
        let bytes: usize = hits
            .iter()
            .map(|x| match x {
                MemoryHit::Turn(t) => t.user.len() + t.assistant.len() + 96,
                MemoryHit::Fact(f) => f.content.len() + 64,
            })
            .sum();
        assert!(bytes <= CONTEXT_LIMIT);
        assert!(!hits
            .iter()
            .any(|x| matches!(x,MemoryHit::Fact(f) if f.content.contains("Blender"))));
    }
    #[test]
    fn rolling_retention_and_explicit_fact_capacity() {
        let tmp = Temp::new();
        let mut s = tmp.open();
        s.set_enabled(true).unwrap();
        for i in 0..TURN_LIMIT + 3 {
            assert!(s.save_turn(&format!("utterance {i}"), "response").unwrap());
        }
        let turns = s.recent_turns(usize::MAX).unwrap();
        assert_eq!(turns.len(), TURN_LIMIT);
        assert_eq!(turns.last().unwrap().user, "utterance 3");
        for i in 0..FACT_LIMIT {
            s.remember(FactKind::Project, &format!("fact {i}")).unwrap();
        }
        assert!(s.remember(FactKind::Project, "extra").is_err());
        assert_eq!(s.facts().unwrap().len(), FACT_LIMIT);
        for _ in 0..AUDIT_LIMIT + 2 {
            s.audit(AuditAction::Click, AuditOutcome::Denied).unwrap();
        }
        assert_eq!(s.audit_entries().unwrap().len(), AUDIT_LIMIT);
        s.clear_memory().unwrap();
        assert!(s.enabled().unwrap());
        assert!(s.facts().unwrap().is_empty());
        assert!(s.recent_turns(100).unwrap().is_empty());
    }
}
