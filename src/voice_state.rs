//! A bounded, latest-wins handoff between the ASR worker and the Win32 editor.
//! Confirmation is bound to a displayed utterance ID and its display time,
//! not to whichever text happens to be in the EDIT control later.
use crate::commands;
use std::{sync::Mutex, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Starting,
    Ready,
    Hearing,
    Error(&'static str),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Cancel,
    Mute,
}
/// Reserved local UI controls; these never become requests to Go.
pub fn control_for(text: &str) -> Option<Control> {
    match commands::normalize(text).as_str() {
        "deja de escuchar"
        | "silencia el micrófono"
        | "silencia el microfono"
        | "apaga el micrófono"
        | "apaga el microfono" => Some(Control::Mute),
        "cancelar" | "cancela" | "detente" | "cancela la tarea" | "cancela esta orden"
        | "detén la tarea" | "deten la tarea" => Some(Control::Cancel),
        _ => None,
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlEvent {
    pub kind: Control,
    pub turn: u64,
}
#[derive(Clone, Debug)]
pub struct Transcript {
    pub turn: u64,
    pub started_at: Option<Instant>,
    pub text: String,
}
#[derive(Debug)]
pub struct Snapshot {
    pub status: Status,
    pub latest_started: u64,
    pub transcript: Option<Transcript>,
    pub control: Option<ControlEvent>,
}
struct Slot {
    dirty: bool,
    status: Status,
    latest_started: u64,
    transcript: Option<Transcript>,
    control: Option<ControlEvent>,
}
pub struct Mailbox(Mutex<Slot>);
impl Default for Mailbox {
    fn default() -> Self {
        Self(Mutex::new(Slot {
            dirty: false,
            status: Status::Starting,
            latest_started: 0,
            transcript: None,
            control: None,
        }))
    }
}
impl Mailbox {
    fn change<T>(&self, f: impl FnOnce(&mut Slot) -> T) -> T {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let result = f(&mut s);
        s.dirty = true;
        result
    }
    pub fn ready(&self) {
        self.change(|s| s.status = Status::Ready);
    }
    pub fn speech(&self) -> u64 {
        self.change(|s| {
            s.latest_started = s
                .latest_started
                .checked_add(1)
                .expect("voice turn exhausted");
            s.status = Status::Hearing;
            s.latest_started
        })
    }
    pub fn finish(&self, t: Transcript) {
        self.change(|s| {
            if t.turn == s.latest_started {
                s.status = Status::Ready;
                // Replacing, never enqueueing. In particular an obsolete confirmation
                // will be overwritten if another finalized phrase arrives while UI is busy.
                if !t.text.trim().is_empty() && t.text.encode_utf16().count() <= 512 {
                    s.transcript = Some(t);
                }
            }
        });
    }
    pub fn control(&self, c: Control) {
        self.change(|s| {
            s.transcript = None;
            if !s.control.is_some_and(|x| x.kind == Control::Mute) {
                s.control = Some(ControlEvent {
                    kind: c,
                    turn: s.latest_started,
                });
            }
            s.status = Status::Ready;
        });
    }
    pub fn error(&self, msg: &'static str) {
        self.change(|s| {
            s.status = Status::Error(msg);
            s.transcript = None;
        });
    }
    pub fn can_submit(&self, turn: u64) -> bool {
        let s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        s.latest_started == turn && s.control.is_none() && s.status == Status::Ready
    }
    pub fn latest_started(&self) -> u64 {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .latest_started
    }
    pub fn discard_pending(&self) -> u64 {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        s.transcript = None;
        s.latest_started
    }
    /// The worker never waits for the UI to consume data. The mutex is held
    /// only for a small ownership swap; painting/launching/modal dialogs are outside.
    pub fn take(&self) -> Option<Snapshot> {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !s.dirty {
            return None;
        }
        s.dirty = false;
        Some(Snapshot {
            status: s.status,
            latest_started: s.latest_started,
            transcript: s.transcript.take(),
            control: s.control.take(),
        })
    }
}
/// Only an explicitly enabled listening session can auto-submit a final.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VoicePermission {
    pub automatic: bool,
    pub go: bool,
}
impl VoicePermission {
    pub const DICTATION: Self = Self {
        automatic: false,
        go: false,
    };
    pub fn orders(go: bool) -> Self {
        Self {
            automatic: true,
            go,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoToken {
    pub session: u64,
    pub turn: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoDecision {
    Send(AutoToken),
    DraftOnly,
    HeldBusy,
    Superseded,
    Ignore,
}
#[derive(Default)]
pub struct AutoSend {
    session: Option<u64>,
    permission: VoicePermission,
    seen: u64,
    hold_through: u64,
    completed_at: Option<Instant>,
    grant: Option<AutoToken>,
}
impl AutoSend {
    pub fn start(&mut self, session: u64, permission: VoicePermission) {
        *self = Self {
            session: Some(session),
            permission,
            ..Default::default()
        };
    }
    pub fn stop(&mut self) {
        *self = Self::default();
    }
    pub fn automatic(&self) -> bool {
        self.session.is_some() && self.permission.automatic
    }
    pub fn cancel_through(&mut self, session: u64, turn: u64) {
        if self.session == Some(session) {
            self.seen = self.seen.max(turn);
            self.grant = None;
        }
    }
    /// A final decoded after a task ends must not replay a turn begun while busy.
    pub fn task_finished(&mut self, session: u64, turn: u64, at: Instant) {
        if self.session == Some(session) {
            self.hold_through = self.hold_through.max(turn);
            self.completed_at = Some(at);
        }
    }
    /// Invoked only for Decision::Replace with the exact final visible in EDIT.
    pub fn displayed_final(
        &mut self,
        session: u64,
        turn: u64,
        latest: u64,
        onset: Option<Instant>,
        text: &str,
        visible: bool,
        busy: bool,
    ) -> AutoDecision {
        if self.session != Some(session) || turn <= self.seen || turn > latest {
            return AutoDecision::Ignore;
        }
        self.seen = turn;
        self.grant = None;
        if !visible {
            return AutoDecision::Ignore;
        }
        if !text.chars().any(char::is_alphanumeric) || !self.permission.automatic {
            return AutoDecision::DraftOnly;
        }
        if turn != latest {
            return AutoDecision::Superseded;
        }
        if busy
            || turn <= self.hold_through
            || onset
                .zip(self.completed_at)
                .is_some_and(|(start, at)| start <= at)
        {
            return AutoDecision::HeldBusy;
        }
        let token = AutoToken { session, turn };
        self.grant = Some(token);
        AutoDecision::Send(token)
    }
    pub fn permits(&self, token: AutoToken, go: bool) -> bool {
        self.session == Some(token.session)
            && self.grant == Some(token)
            && self.permission.automatic
            && (!go || self.permission.go)
    }
    /// Consume before dispatch; a failed request never retries automatically.
    pub fn claim(&mut self, token: AutoToken, go: bool) -> bool {
        if !self.permits(token, go) {
            return false;
        }
        self.grant = None;
        true
    }
}
#[derive(Debug, PartialEq, Eq)]
enum Origin {
    Empty,
    Manual,
    StaleVoice,
    Voice {
        session: u64,
        turn: u64,
        text: String,
        shown_at: Instant,
    },
}
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Ignore,
    KeepManual,
    Replace { turn: u64, text: String },
    Confirm { draft: String },
    RefuseConfirmation,
}
pub struct Draft {
    session: Option<u64>,
    seen: u64,
    origin: Origin,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            session: None,
            seen: 0,
            origin: Origin::Empty,
        }
    }
}
impl Draft {
    pub fn start(&mut self, session: u64) {
        self.stop();
        self.session = Some(session);
        self.seen = 0;
    }
    pub fn stop(&mut self) {
        self.session = None;
        if matches!(self.origin, Origin::Voice { .. }) {
            self.origin = Origin::StaleVoice;
        }
    }
    pub fn manual(&mut self, text: &str) {
        self.origin = if text.trim().is_empty() {
            Origin::Empty
        } else {
            Origin::Manual
        };
    }
    pub fn clear(&mut self) {
        self.origin = Origin::Empty;
    }
    pub fn is_voice(&self) -> bool {
        matches!(self.origin, Origin::Voice { .. } | Origin::StaleVoice)
    }
    pub fn displayed(&mut self, session: u64, turn: u64, text: String, shown_at: Instant) {
        if self.session == Some(session) && self.seen == turn {
            self.origin = Origin::Voice {
                session,
                turn,
                text,
                shown_at,
            };
        }
    }
    pub fn matches_displayed(&self, session: u64, turn: u64, current: &str) -> bool {
        matches!(&self.origin,Origin::Voice{session:s,turn:t,text,..} if *s==session&&*t==turn&&text==current)
    }
    pub fn discard(&mut self, session: u64, turn: u64) {
        if self.session == Some(session) {
            self.seen = self.seen.max(turn);
        }
    }
    pub fn receive(
        &mut self,
        session: u64,
        latest_started: u64,
        t: Transcript,
        current: &str,
    ) -> Decision {
        if self.session != Some(session) || t.turn <= self.seen || t.turn > latest_started {
            return Decision::Ignore;
        }
        self.seen = t.turn;
        if matches!(&self.origin,Origin::Voice{text,..} if text!=current) {
            // EN_CHANGE handles deliberate edits; this also fails closed if a change
            // happened without a normal edit notification.
            self.manual(current);
        }
        let text = t.text.trim();
        if text.is_empty() || text.encode_utf16().count() > 512 {
            return Decision::Ignore;
        }
        if commands::normalize(text) == "confirma esta orden" {
            let valid = matches!(&self.origin,
                Origin::Voice{session:shown_session,turn,text,shown_at}
                if *shown_session==session
                  && turn.checked_add(1)==Some(t.turn)
                  && *text==current
                  && latest_started==t.turn
                  && t.started_at.is_some_and(|onset|onset>=*shown_at));
            if valid {
                return Decision::Confirm {
                    draft: current.to_owned(),
                };
            }
            return Decision::RefuseConfirmation;
        }
        if matches!(self.origin, Origin::Manual) && !current.trim().is_empty() {
            return Decision::KeepManual;
        }
        Decision::Replace {
            turn: t.turn,
            text: text.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn transcript(turn: u64, text: &str, start: Instant) -> Transcript {
        Transcript {
            turn,
            started_at: Some(start),
            text: text.into(),
        }
    }
    fn replace(
        d: &mut Draft,
        session: u64,
        turn: u64,
        text: &str,
        current: &str,
        start: Instant,
        shown: Instant,
    ) -> String {
        match d.receive(session, turn, transcript(turn, text, start), current) {
            Decision::Replace { turn, text } => {
                d.displayed(session, turn, text.clone(), shown);
                text
            }
            other => panic!("unexpected: {other:?}"),
        }
    }
    #[test]
    fn final_auto_orders_send_once_and_next_final_can_send_when_idle() {
        let now = Instant::now();
        let mut a = AutoSend::default();
        a.start(1, VoicePermission::orders(true));
        let AutoDecision::Send(first) =
            a.displayed_final(1, 1, 1, Some(now), "abre Chrome", true, false)
        else {
            panic!("first final not sent")
        };
        assert!(a.claim(first, true));
        assert!(!a.claim(first, true));
        assert_eq!(
            a.displayed_final(1, 1, 1, Some(now), "abre Chrome", true, false),
            AutoDecision::Ignore
        );
        let AutoDecision::Send(second) = a.displayed_final(1, 2, 2, Some(now), "hola", true, false)
        else {
            panic!("second final not sent")
        };
        assert!(a.claim(second, true));
    }
    #[test]
    fn busy_final_is_visible_only_and_late_decode_never_replays() {
        let now = Instant::now();
        let mut a = AutoSend::default();
        a.start(2, VoicePermission::orders(true));
        assert_eq!(
            a.displayed_final(2, 1, 1, Some(now), "ocupado", true, true),
            AutoDecision::HeldBusy
        );
        a.task_finished(2, 2, now);
        assert_eq!(
            a.displayed_final(2, 2, 2, None, "tarde", true, false),
            AutoDecision::HeldBusy
        );
        assert_eq!(
            a.displayed_final(2, 3, 3, Some(now), "empezó antes", true, false),
            AutoDecision::HeldBusy
        );
        assert!(matches!(
            a.displayed_final(
                2,
                4,
                4,
                Some(now + Duration::from_secs(1)),
                "nueva frase",
                true,
                false
            ),
            AutoDecision::Send(_)
        ));
    }
    #[test]
    fn permissions_manual_superseded_and_cancellation_fail_closed() {
        let mut a = AutoSend::default();
        a.start(3, VoicePermission::DICTATION);
        assert_eq!(
            a.displayed_final(3, 1, 1, None, "dictado", true, false),
            AutoDecision::DraftOnly
        );
        a.start(4, VoicePermission::orders(false));
        assert_eq!(
            a.displayed_final(4, 1, 2, None, "vieja", true, false),
            AutoDecision::Superseded
        );
        assert_eq!(
            a.displayed_final(4, 2, 2, None, "no visible", false, false),
            AutoDecision::Ignore
        );
        let AutoDecision::Send(token) = a.displayed_final(4, 3, 3, None, "local", true, false)
        else {
            panic!()
        };
        assert!(!a.permits(token, true));
        assert!(a.permits(token, false));
        a.cancel_through(4, 3);
        assert!(!a.claim(token, false));
        a.stop();
        assert_eq!(
            a.displayed_final(4, 4, 4, None, "viejo resultado", true, false),
            AutoDecision::Ignore
        );
    }
    #[test]
    fn mailbox_final_authorization_revoked_by_new_speech_or_urgent_controls() {
        let bus = Mailbox::default();
        let t = bus.speech();
        assert!(!bus.can_submit(t));
        bus.finish(Transcript {
            turn: t,
            started_at: None,
            text: "hola".into(),
        });
        assert!(bus.can_submit(t));
        let next = bus.speech();
        assert!(!bus.can_submit(t));
        assert!(!bus.can_submit(next));
        bus.control(Control::Mute);
        assert!(!bus.can_submit(next));
        assert_eq!(bus.discard_pending(), next);
        assert!(bus.take().unwrap().control.is_some());
    }
    #[test]
    fn explicit_controls_local_only() {
        assert_eq!(control_for("Apaga el micrófono."), Some(Control::Mute));
        assert_eq!(control_for("Cancela la tarea"), Some(Control::Cancel));
        for text in [
            "explica cómo cancelar un vuelo",
            "para qué sirve Chrome",
            "cancela la suscripción",
            "confirma esta orden",
            "abre Chrome",
        ] {
            assert_eq!(control_for(text), None);
        }
    }
    #[test]
    fn three_unconfirmed_phrases_replace_and_confirmation_selects_only_latest() {
        let now = Instant::now();
        let mut d = Draft::default();
        d.start(5);
        let a = replace(&mut d, 5, 1, "abre chrome", "", now, now);
        let b = replace(&mut d, 5, 2, "abre notas", &a, now, now);
        let c = replace(&mut d, 5, 3, "abre blender", &b, now, now);
        assert_eq!(c, "abre blender");
        let mut catalog = commands::Catalog::new();
        commands::app(&mut catalog, "Chrome", "chrome.exe".into());
        commands::app(&mut catalog, "Blender", "blender.exe".into());
        assert_ne!(commands::local(&catalog, &a), commands::local(&catalog, &c));
        assert!(commands::voice_confirmation(
            &catalog,
            &c,
            true,
            "confirma esta orden"
        ));

        assert_eq!(
            d.receive(
                5,
                4,
                transcript(4, "confirma esta orden", now + Duration::from_millis(1)),
                &c
            ),
            Decision::Confirm {
                draft: "abre blender".into()
            }
        );
    }
    #[test]
    fn mailbox_retains_only_latest_during_ui_stall_no_overflow() {
        let b = Mailbox::default();
        for _ in 0..1000 {
            let turn = b.speech();
            b.finish(transcript(turn, &format!("frase {turn}"), Instant::now()));
        }
        let s = b.take().unwrap();
        assert_eq!(s.latest_started, 1000);
        assert_eq!(s.transcript.unwrap().text, "frase 1000");
        assert!(b.take().is_none());
    }
    #[test]
    fn manual_edit_is_preserved_and_cannot_be_voice_confirmed() {
        let now = Instant::now();
        let mut d = Draft::default();
        d.start(1);
        let _ = replace(&mut d, 1, 1, "abre chrome", "", now, now);
        d.manual("mi texto");
        assert_eq!(
            d.receive(1, 2, transcript(2, "abre blender", now), "mi texto"),
            Decision::KeepManual
        );
        assert_eq!(
            d.receive(1, 3, transcript(3, "confirma esta orden", now), "mi texto"),
            Decision::RefuseConfirmation
        );
        d.manual("");
        assert_eq!(
            replace(&mut d, 1, 4, "abre notas", "", now, now),
            "abre notas"
        );
    }
    #[test]
    fn unshown_newer_phrase_invalidates_confirmation_and_old_results() {
        let now = Instant::now();
        let mut d = Draft::default();
        d.start(7);
        let a = replace(&mut d, 7, 1, "abre chrome", "", now, now);
        // Turn 2 was overwritten in the mailbox; a confirmation for turn 3
        // is not consent to turn 1 even if turn 1 still appears in the editor.
        assert_eq!(
            d.receive(7, 3, transcript(3, "confirma esta orden", now), &a),
            Decision::RefuseConfirmation
        );
        assert_eq!(
            d.receive(7, 3, transcript(2, "abre notas", now), &a),
            Decision::Ignore
        );
        let b = replace(&mut d, 7, 4, "abre notas", &a, now, now);
        assert_eq!(
            d.receive(7, 6, transcript(5, "confirma esta orden", now), &b),
            Decision::RefuseConfirmation
        );
    }
    #[test]
    fn confirmation_started_before_display_or_unknown_capture_time_is_refused() {
        let now = Instant::now();
        let mut d = Draft::default();
        d.start(1);
        let shown = now + Duration::from_secs(1);
        let a = replace(&mut d, 1, 1, "abre chrome", "", now, shown);
        assert_eq!(
            d.receive(1, 2, transcript(2, "confirma esta orden", now), &a),
            Decision::RefuseConfirmation
        );
        let b = replace(&mut d, 1, 3, "abre notas", &a, now, shown);
        assert_eq!(
            d.receive(
                1,
                4,
                Transcript {
                    turn: 4,
                    started_at: None,
                    text: "confirma esta orden".into()
                },
                &b
            ),
            Decision::RefuseConfirmation
        );
    }
    #[test]
    fn cancellation_restart_drops_late_results_but_voice_can_replace_stale_draft() {
        let now = Instant::now();
        let mut d = Draft::default();
        d.start(2);
        let a = replace(&mut d, 2, 1, "abre chrome", "", now, now);
        d.stop();
        assert_eq!(
            d.receive(2, 2, transcript(2, "confirma esta orden", now), &a),
            Decision::Ignore
        );
        d.start(3);
        assert_eq!(
            d.receive(2, 3, transcript(3, "abre notas", now), &a),
            Decision::Ignore
        );
        assert_eq!(
            d.receive(3, 1, transcript(1, "confirma esta orden", now), &a),
            Decision::RefuseConfirmation
        );
        assert_eq!(
            replace(&mut d, 3, 2, "abre blender", &a, now, now),
            "abre blender"
        );
    }
    #[test]
    fn cancelling_old_turn_does_not_discard_a_new_later_phrase() {
        let now = Instant::now();
        let b = Mailbox::default();
        b.ready();
        let cancel_turn = b.speech();
        b.control(Control::Cancel);
        let next = b.speech();
        b.finish(transcript(next, "abre notas", now));
        let s = b.take().unwrap();
        assert_eq!(s.status, Status::Ready);
        assert_eq!(s.control.unwrap().turn, cancel_turn);
        let mut d = Draft::default();
        d.start(9);
        d.discard(9, cancel_turn);
        d.clear();
        assert_eq!(
            d.receive(9, s.latest_started, s.transcript.unwrap(), ""),
            Decision::Replace {
                turn: next,
                text: "abre notas".into()
            }
        );
    }
    #[test]
    fn empty_invalid_and_control_do_not_overwrite_and_urgent_mute_wins() {
        let b = Mailbox::default();
        let a = b.speech();
        b.finish(transcript(a, "abre chrome", Instant::now()));
        let c = b.speech();
        b.finish(transcript(c, "", Instant::now()));
        assert_eq!(b.take().unwrap().transcript.unwrap().text, "abre chrome");
        b.control(Control::Cancel);
        b.control(Control::Mute);
        b.control(Control::Cancel);
        b.error("closed");
        let s = b.take().unwrap();
        assert_eq!(s.control.map(|c| c.kind), Some(Control::Mute));
        assert!(s.transcript.is_none());
    }
}
