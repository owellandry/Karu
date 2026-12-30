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
