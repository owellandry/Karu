// Logical dimensions. Transparent margins hold the floating shadow.
pub const W: i32 = 432;
pub const H: i32 = 106;
pub const TOP: i32 = 52;
pub const MIC: i32 = 366;
pub const SEND: i32 = 396;
pub const BG: u32 = 0x222326;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Phase {
    #[default]
    Idle,
    Listening,
    Hearing,
    Starting,
    Result(&'static str),
}
impl Phase {
    pub fn busy(self) -> bool {
        matches!(self, Self::Listening | Self::Starting | Self::Hearing)
    }
    pub fn label(self) -> Option<&'static str> {
        match self {
            Self::Idle => None,
            Self::Listening => Some("Escuchando · Di «abre Chrome»"),
            Self::Hearing => Some("Voz detectada…"),
            Self::Starting => Some("Iniciando micrófono…"),
            Self::Result(text) => Some(text),
        }
    }
}
pub fn chrome(input: &str) -> bool {
    matches!(
        input.trim().to_lowercase().as_str(),
        "abre chrome" | "abre google chrome"
    )
}
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Hit {
    #[default]
    None,
    Mic,
    Action,
}
pub fn hit(x: i32, y: i32, busy: bool) -> Hit {
    if !(TOP + 6..TOP + 30).contains(&y) {
        return Hit::None;
    }
    if (SEND - 12..SEND + 12).contains(&x) {
        Hit::Action
    } else if !busy && (MIC - 12..MIC + 12).contains(&x) {
        Hit::Mic
    } else {
        Hit::None
    }
}
// Signed distance to a horizontal capsule, in logical pixels.
fn distance(x: f32, y: f32, left: f32, right: f32, cy: f32, r: f32) -> f32 {
    let dx = x - x.clamp(left + r, right - r);
    dx.hypot(y - cy) - r
}
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = (t.clamp(0., 1.) * 256.) as u32;
    let c = |m: u32| (((a & m) * (256 - t) + (b & m) * t) >> 8) & m;
    c(0xff00ff) | c(0xff00)
}
pub fn background(
    pixels: &mut [u32],
    width: usize,
    scale: f32,
    status: bool,
    focused: bool,
    hover: Hit,
    busy: bool,
) {
    for (i, p) in pixels.iter_mut().enumerate() {
        let x = ((i % width) as f32 + 0.5) / scale;
        let y = ((i / width) as f32 + 0.5) / scale;
        let mut d = distance(x, y, 18., 414., 70., 18.);
        if status {
            d = d.min(distance(x, y, 91., 341., 29., 14.));
        }
        let coverage = (0.5 - d * scale).clamp(0., 1.);
        let shadow = 0.28 * (1. - (d - 2.).max(0.) / 15.).max(0.).powi(2);
        let alpha = coverage + (1. - coverage) * shadow;
        let mut rgb = mix(
            BG,
            if focused { 0x66686e } else { 0x45464a },
            (d + 1.) * scale + 0.5,
        );
        if y > 52. && x > 350. {
            let dy = y - 70.;
            let ds = (x - SEND as f32).hypot(dy);
            rgb = mix(
                rgb,
                if busy {
                    0xffb6ae
                } else if hover == Hit::Action {
                    0xd9dbe0
                } else {
                    0xf5f5f6
                },
                0.5 + (12. - ds) * scale,
            );
            if hover == Hit::Mic && !busy {
                rgb = mix(
                    rgb,
                    0x414246,
                    0.5 + (12. - (x - MIC as f32).hypot(dy)) * scale,
                );
            }
        }
        *p = ((alpha * 255.).round() as u32) << 24 | mix(0, rgb, coverage);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_are_exact() {
        assert!(chrome(" Abre Chrome ") && chrome("abre google chrome"));
        for phrase in [
            "no abras chrome",
            "abre Chrome en incógnito",
            "abre notas",
            "abre chrome & calc",
            "",
        ] {
            assert!(!chrome(phrase));
        }
    }
    #[test]
    fn voice_rules() {
        assert_eq!(spanish("409;C0A"), Some(0xc0a));
        assert_eq!(spanish("240A"), Some(0x240a));
        assert_eq!(spanish("409;416"), None);
        assert!(accepted(1, 0));
        assert!(!accepted(2, 1));
        assert!(!accepted(1, -1));
    }
    #[test]
    fn targets() {
        assert_eq!(hit(MIC, 70, false), Hit::Mic);
        assert_eq!(hit(MIC, 70, true), Hit::None);
        assert_eq!(hit(SEND, 70, true), Hit::Action);
        assert_eq!(hit(SEND, 42, false), Hit::None);
    }
    #[test]
    fn phase_labels() {
        assert!(Phase::Idle.label().is_none());
        assert!(Phase::Listening.busy());
        assert!(Phase::Hearing.busy());
        assert!(Phase::Starting.label().is_some());
        assert!(!Phase::Result("ok").busy());
    }
    #[test]
    fn alpha_and_scaling() {
        for dpi in [96, 120, 144, 192] {
            let w = (W * dpi / 96) as usize;
            let mut pixels = vec![0; w * (H * dpi / 96) as usize];
            for status in [false, true] {
                background(
                    &mut pixels,
                    w,
                    dpi as f32 / 96.,
                    status,
                    true,
                    Hit::None,
                    false,
                );
                let at =
                    |x: i32, y: i32| pixels[(y * dpi / 96) as usize * w + (x * dpi / 96) as usize];
                assert_eq!(at(0, 0), 0);
                assert_eq!(at(200, 70), 0xff000000 | BG);
                assert_eq!(at(200, 29) >> 24 == 255, status);
                assert!(pixels
                    .iter()
                    .all(|&p| [0, 8, 16].iter().all(|s| (p >> s) & 255 <= p >> 24)));
            }
        }
    }
}

pub fn spanish(languages: &str) -> Option<u16> {
    languages
        .split(';')
        .filter_map(|s| u16::from_str_radix(s.trim(), 16).ok())
        .find(|n| n & 0x3ff == 10)
}
pub fn accepted(rule: u32, confidence: i8) -> bool {
    rule == 1 && confidence >= 0
}

pub fn voice_timeout(stream: bool, signal: bool, speech: bool) -> &'static str {
    if speech {
        "Oí voz, sin orden reconocida"
    } else if signal {
        "Hay sonido, sin voz clara"
    } else if stream {
        "Sin señal · Revisa la entrada"
    } else {
        "El micrófono no envió audio"
    }
}
#[test]
fn distinguish_audio_failures() {
    let mut messages = std::collections::HashSet::new();
    for (stream, signal, speech) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (true, true, true),
    ] {
        assert!(messages.insert(voice_timeout(stream, signal, speech)));
    }
}
