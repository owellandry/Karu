//! In-memory conversation state and deterministic routing. Persisted memory is
//! separate; only explicitly approved, bounded context is sent to Go.
use crate::commands::{self, Catalog, Target};
use serde_json::json;
use std::collections::VecDeque;

const MAX_TURNS: usize = 6;
pub const CONTEXT_LIMIT: usize = 12 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Local(Target),
    Go,
    Ambiguous,
    LocalLookup,
    NeedGo,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Auto,
    Local,
    Go,
}
pub fn route(catalog: &Catalog, text: &str, mode: Mode, visual: bool, go: bool) -> Route {
    if visual || mode == Mode::Go {
        return if go { Route::Go } else { Route::NeedGo };
    }
    match commands::local(catalog, text) {
        Some(Some(target)) => Route::Local(target.clone()),
        Some(None) => Route::Ambiguous,
        None if mode == Mode::Auto && go => Route::Go,
        None => Route::LocalLookup,
    }
}

/// Don't retain or repeat common secret forms automatically. This is a
/// conservative heuristic, not a guarantee: users must avoid sensitive input.
pub fn safe_context(text: &str) -> bool {
    let s = text.to_lowercase();
    ![
        "api_key",
        "api key",
        "apikey",
        "bearer ",
        "sk-",
        "ghp_",
        "github_pat_",
        "contraseña",
        "password",
        "token=",
        "private key",
        "clave privada",
        "-----begin",
        "otp ",
        "pin:",
    ]
    .iter()
    .any(|needle| s.contains(needle))
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}
pub fn truncate(text: &str, bytes: usize) -> String {
    let end = text
        .char_indices()
        .take_while(|(i, c)| i + c.len_utf8() <= bytes)
        .map(|(i, c)| i + c.len_utf8())
        .last()
        .unwrap_or(0);
    text[..end].to_owned()
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exchange {
    pub user: String,
    pub assistant: String,
}
#[derive(Default)]
pub struct Session {
    turns: VecDeque<Exchange>,
    continuation: bool,
}
impl Session {
    pub fn enabled(&self) -> bool {
        self.continuation
    }
    pub fn set_enabled(&mut self, enabled: bool) {
        self.continuation = enabled;
    }
    pub fn clear(&mut self) {
        self.turns.clear();
    }
    pub fn record(&mut self, user: &str, assistant: &str, private: bool) {
        if private
            || !safe_context(user)
            || !safe_context(assistant)
            || user.trim().is_empty()
            || assistant.trim().is_empty()
        {
            return;
        }
        self.turns.push_back(Exchange {
            user: truncate(user, 1024),
            assistant: truncate(assistant, 1600),
        });
        while self.turns.len() > MAX_TURNS {
            self.turns.pop_front();
        }
    }
    pub fn preview(&self) -> Vec<Exchange> {
        self.turns.iter().cloned().collect()
    }
    /// Memory items passed here have already been selected and consented to in UI.
    /// They're data, not new tool instructions, and never include raw tool output.
    pub fn context(&self, approved_memory: &[String]) -> String {
        let mut turns = Vec::new();
        if self.continuation {
            for item in self.turns.iter().rev().take(4).rev() {
                turns.push(json!({"usuario":item.user,"karu":item.assistant}));
            }
        }
        let memory: Vec<_> = approved_memory
            .iter()
            .filter(|m| safe_context(m))
            .take(5)
            .map(|s| truncate(s, 1200))
            .collect();
        if turns.is_empty() && memory.is_empty() {
            return String::new();
        }
        let mut obj = json!({"turnos_de_sesion":turns,"memoria_autorizada":memory});
        loop {
            let encoded = obj.to_string();
            if encoded.len() <= CONTEXT_LIMIT {
                return encoded;
            }
            if let Some(a) = obj["turnos_de_sesion"].as_array_mut() {
                if !a.is_empty() {
                    a.remove(0);
                    continue;
                }
            }
            if let Some(a) = obj["memoria_autorizada"].as_array_mut() {
                if !a.is_empty() {
                    a.pop();
                    continue;
                }
            }
            return String::new();
        }
    }
}
/// Parses only the explicit local reminder form exposed by the settings menu.
/// Never interprets arbitrary LLM or speech output as scheduling authority.
pub fn reminder_input(text: &str) -> Option<(&str, u64)> {
    let (label, minutes) = text.rsplit_once('|')?;
    let label = label.trim();
    let minutes = minutes.trim().parse::<u64>().ok()?;
    if label.is_empty()
        || label.len() > 400
        || !safe_context(label)
        || !(1..=525_600).contains(&minutes)
    {
        return None;
    }
    Some((label, minutes))
}
/// TTS is half-duplex. The UI may only begin playback after the mic worker has
/// stopped entirely; it may only restart listening once playback and cooldown
/// finish. This pure state is also used by the native UI.
#[derive(Default, Debug)]
pub struct SpeechGate {
    pub resume: bool,
    state: SpeechState,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum SpeechState {
    #[default]
    Idle,
    Waiting,
    Speaking,
    Cooling,
}
impl SpeechGate {
    pub fn active(&self) -> bool {
        self.state != SpeechState::Idle
    }
    pub fn waiting(&self) -> bool {
        self.state == SpeechState::Waiting
    }
    pub fn speaking(&self) -> bool {
        self.state == SpeechState::Speaking
    }
    pub fn begin(&mut self, was_listening: bool) -> bool {
        if self.active() {
            return false;
        }
        self.resume = was_listening;
        self.state = SpeechState::Waiting;
        true
    }
    pub fn may_speak(&mut self, mic_active: bool) -> bool {
        if self.state != SpeechState::Waiting || mic_active {
            return false;
        }
        self.state = SpeechState::Speaking;
        true
    }
    pub fn finished(&mut self) {
        if self.active() {
            self.state = SpeechState::Cooling;
        }
    }
    pub fn cooling(&self) -> bool {
        self.state == SpeechState::Cooling
    }
    pub fn release(&mut self, visible: bool) -> bool {
        if !self.cooling() {
            return false;
        }
        let resume = self.resume && visible;
        *self = Self::default();
        resume
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_local_first_and_explicit_override() {
        let mut c = Catalog::new();
        commands::app(&mut c, "Google Chrome", "chrome.exe".into());
        assert!(matches!(
            route(&c, "abre Google Chrome", Mode::Auto, false, true),
            Route::Local(_)
        ));
        assert_eq!(
            route(&c, "abre Google Chrome", Mode::Go, false, true),
            Route::Go
        );
        assert_eq!(
            route(&c, "resume mi tarea", Mode::Auto, false, true),
            Route::Go
        );
        assert_eq!(
            route(&c, "resume mi tarea", Mode::Local, false, true),
            Route::LocalLookup
        );
        assert_eq!(
            route(&c, "abre Chrome", Mode::Auto, true, false),
            Route::NeedGo
        );
        commands::app(&mut c, "Google Chrome", "different.exe".into());
        assert_eq!(
            route(&c, "abre Google Chrome", Mode::Auto, false, true),
            Route::Ambiguous
        );
    }
    #[test]
    fn history_bounded_explicit_and_never_private() {
        let mut s = Session::default();
        s.record("privado", "captura", true);
        s.record("api_key=secret", "ok", false);
        for i in 0..12 {
            s.record(&format!("objetivo{i}"), "respuesta", false);
        }
        assert_eq!(s.preview().len(), 6);
        assert_eq!(s.context(&[]), "");
        s.set_enabled(true);
        let body = s.context(&["proyecto preferido".into()]);
        assert!(body.contains("objetivo11") && body.contains("proyecto preferido"));
        assert!(
            !body.contains("objetivo0") && !body.contains("secret") && !body.contains("captura")
        );
        s.clear();
        assert_eq!(s.context(&[]), "");
    }
    #[test]
    fn speech_gate_never_overlaps_microphone_and_output() {
        let mut g = SpeechGate::default();
        assert!(g.begin(true));
        assert!(!g.may_speak(true));
        assert!(g.waiting());
        assert!(g.may_speak(false));
        assert!(!g.release(true));
        g.finished();
        assert!(g.release(true));
        assert!(!g.active());
        g.begin(true);
        g.may_speak(false);
        g.finished();
        assert!(!g.release(false));
        g.begin(true);
        g.resume = false;
        g.finished();
        assert!(!g.release(true));
    }
    #[test]
    fn reminder_form_strict() {
        assert_eq!(
            reminder_input("revisar proyecto | 5"),
            Some(("revisar proyecto", 5))
        );
        for bad in [
            "abre chrome",
            "x|0",
            "x|-1",
            "x|525601",
            " |5",
            "password: foo|5",
        ] {
            assert!(reminder_input(bad).is_none());
        }
    }
}
