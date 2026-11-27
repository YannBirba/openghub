//! Macro view-model, mirroring G HUB's macro card (`MACRO_PLAYBACK`): a
//! repeat mode, step lanes (`pressActions` / `holdActions` /
//! `releaseActions`, or `simpleActions`), standard delays, plus the local
//! validation that `GET /macros/validate` performs (same result codes).

use gpui_kit::SharedString;

use crate::i18n::{t, t_args};
use crate::validate::{self, NameError};

/// Standard delay between actions (`defaultDelay:50`).
pub const DEFAULT_DELAY_MS: u32 = 50;

/// Colours offered for a macro (F-MAC-12) and a command category
/// (F-ASG-24), as swatches. HYPOTHESIS: G HUB offers a free colour picker
/// (starting at `#00ffff`); a fixed set of swatches is offered here, any
/// stored colour is shown as is.
pub const MACRO_COLORS: [[u8; 3]; 8] = [
    [0x00, 0xff, 0xff],
    [0x00, 0xa9, 0xe0],
    [0x2e, 0xcc, 0x71],
    [0xf1, 0xc4, 0x0f],
    [0xff, 0x8c, 0x00],
    [0xff, 0x00, 0x3e],
    [0xe0, 0x40, 0xfb],
    [0xe3, 0xe3, 0xe3],
];

/// `#rrggbb` (lower-case, as G HUB writes it).
pub fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// Colour of the command category `tag` in an application's
/// `categoryColors` (F-ASG-24).
pub fn category_color(colors: &[ogh_model::CategoryColor], tag: &str) -> Option<[u8; 3]> {
    colors.iter().find(|c| c.tag == tag).and_then(|c| ogh_model::color::parse_hex(&c.hex))
}

/// Cards of the macros list grouped by command category (F-ASG-24, as
/// G HUB's COMMANDS tab groups `card.category`): cards without a category
/// first, then one group per category in order of first appearance.
pub fn group_by_category<T>(cards: Vec<(String, T)>) -> Vec<(String, Vec<T>)> {
    let mut groups: Vec<(String, Vec<T>)> = Vec::new();
    for (group, card) in cards {
        match groups.iter_mut().find(|g| g.0 == group) {
            Some(g) => g.1.push(card),
            None => groups.push((group, vec![card])),
        }
    }
    // Stable: keeps the order of first appearance among categories.
    groups.sort_by_key(|g| !g.0.is_empty());
    groups
}
/// Upper bound accepted for a delay step (1 hour).
pub const MAX_DELAY_MS: u32 = 3_600_000;
/// Text-entry action limit (`maxChars:150`).
pub const TEXT_MAX: usize = 150;
pub const MACRO_NAME_MAX: usize = 64;
/// Wheel notches of one scroll step: G HUB's field takes 3 digits.
pub const WHEEL_TICKS_MAX: u16 = 999;

/// The scroll-step field as typed: digits only, 3 at most (G HUB's
/// `maxLength: 3`).
pub fn ticks_field(raw: &str) -> String {
    raw.chars().filter(char::is_ascii_digit).take(3).collect()
}

/// Notches of a scroll-step field, `1..=WHEEL_TICKS_MAX`.
pub fn parse_ticks(field: &str) -> Option<u16> {
    field.trim().parse::<u16>().ok().filter(|n| (1..=WHEEL_TICKS_MAX).contains(n))
}

/// Wheel direction of a scroll step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelDir {
    Up,
    Down,
    Left,
    Right,
}

impl WheelDir {
    pub const ALL: [WheelDir; 4] = [Self::Up, Self::Down, Self::Left, Self::Right];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Up => "ASSIGNMENT_NAME_WHEEL_UP",
            Self::Down => "ASSIGNMENT_NAME_WHEEL_DOWN",
            Self::Left => "ASSIGNMENT_NAME_WHEEL_LEFT",
            Self::Right => "ASSIGNMENT_NAME_WHEEL_RIGHT",
        }
    }

    /// G HUB's `{isPositive, hidUsage}` (6 vertical, 7 horizontal).
    pub fn wheel(self) -> (bool, u32) {
        match self {
            Self::Up => (true, 6),
            Self::Down => (false, 6),
            Self::Right => (true, 7),
            Self::Left => (false, 7),
        }
    }

    pub fn from_wheel(positive: bool, usage: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.wheel() == (positive, usage))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatMode {
    NoRepeat,
    RepeatWhileHolding,
    Toggle,
    Sequence,
}

impl RepeatMode {
    pub const ALL: [RepeatMode; 4] = [Self::NoRepeat, Self::RepeatWhileHolding, Self::Toggle, Self::Sequence];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::NoRepeat => "MACRO_EDITOR_MACRO_TYPE_NO_REPEAT",
            Self::RepeatWhileHolding => "MACRO_EDITOR_MACRO_TYPE_REPEAT",
            Self::Toggle => "MACRO_EDITOR_MACRO_TYPE_TOGGLE",
            Self::Sequence => "MACRO_EDITOR_MACRO_TYPE_SEQUENCE",
        }
    }

    pub fn help_key(self) -> &'static str {
        match self {
            Self::NoRepeat => "MACRO_EDITOR_MACRO_TYPE_HELP_NO_REPEAT",
            Self::RepeatWhileHolding => "MACRO_EDITOR_MACRO_TYPE_HELP_REPEAT",
            Self::Toggle => "MACRO_EDITOR_MACRO_TYPE_HELP_TOGGLE",
            Self::Sequence => "MACRO_EDITOR_MACRO_TYPE_HELP_SEQUENCE",
        }
    }
}

/// Sequence lanes; other modes only use [`Lane::Press`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    Press,
    Hold,
    Release,
}

impl Lane {
    pub const ALL: [Lane; 3] = [Self::Press, Self::Hold, Self::Release];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Press => "MACRO_EDITOR_HEADER_ON_PRESS",
            Self::Hold => "MACRO_EDITOR_HEADER_ON_HOLD",
            Self::Release => "MACRO_EDITOR_HEADER_ON_RELEASE",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseBtn {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

impl MouseBtn {
    pub const ALL: [MouseBtn; 5] = [Self::Left, Self::Right, Self::Middle, Self::Back, Self::Forward];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Left => "ASSIGNMENT_NAME_PRIMARY_CLICK",
            Self::Right => "ASSIGNMENT_NAME_SECONDARY_CLICK",
            Self::Middle => "ASSIGNMENT_NAME_MIDDLE_CLICK",
            Self::Back => "ASSIGNMENT_NAME_BACK",
            Self::Forward => "ASSIGNMENT_NAME_FORWARD",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKey {
    PlayPause,
    Next,
    Previous,
    Stop,
    Mute,
}

impl MediaKey {
    pub const ALL: [MediaKey; 5] = [Self::PlayPause, Self::Next, Self::Previous, Self::Stop, Self::Mute];

    /// G HUB preset name and `media.usage` of the key.
    pub fn preset(self) -> (&'static str, &'static str) {
        match self {
            Self::PlayPause => ("MEDIA_PLAY_PAUSE", "PLAY_PAUSE"),
            Self::Next => ("NEXT_TRACK", "NEXT_TRACK"),
            Self::Previous => ("PREVIOUS_TRACK", "PREVIOUS_TRACK"),
            Self::Stop => ("MEDIA_STOP", "STOP"),
            Self::Mute => ("VOLUME_MUTE", "MUTE"),
        }
    }

    /// The key of a `media.usage`.
    pub fn from_usage(usage: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.preset().1 == usage)
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::PlayPause => "ASSIGNMENT_NAME_MEDIA_PLAY_PAUSE",
            Self::Next => "ASSIGNMENT_NAME_NEXT_TRACK",
            Self::Previous => "ASSIGNMENT_NAME_PREVIOUS_TRACK",
            Self::Stop => "ASSIGNMENT_NAME_MEDIA_STOP",
            Self::Mute => "ASSIGNMENT_NAME_MUTE_SPEAKERS",
        }
    }
}

/// One action of a macro.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    KeyDown(String),
    KeyUp(String),
    MouseDown(MouseBtn),
    MouseUp(MouseBtn),
    Delay(u32),
    Text(String),
    Media(MediaKey),
    /// Scroll step: direction and notches (1–999).
    Wheel(WheelDir, u16),
    Launch(String),
    /// Editing / OS shortcut of [`crate::cards::system_shortcuts`] (its
    /// name key).
    Shortcut(&'static str),
    /// F-MAC-09: applies the saved lighting effect `id` (F-LGT-22), shown
    /// with its `name`.
    Effect { id: String, name: String },
}

/// F-MAC-09: the saved effect after `id` in `effects` (`(id, name)`),
/// wrapping around; the first one when `id` is not listed.
pub fn next_effect<'a>(effects: &'a [(String, String)], id: &str) -> Option<&'a (String, String)> {
    let next = effects.iter().position(|e| e.0 == id).map_or(0, |i| i + 1);
    effects.get(next % effects.len().max(1))
}

/// A macro (draft or saved). Steps carry their lane.
#[derive(Clone, Debug, PartialEq)]
pub struct MacroDef {
    pub id: String,
    pub name: String,
    pub application_id: String,
    pub mode: RepeatMode,
    pub steps: Vec<(Lane, Step)>,
    pub use_default_delay: bool,
    pub default_delay: u32,
    /// Colour of the macro (F-MAC-12); `None`: no colour.
    pub color: Option<[u8; 3]>,
}

impl MacroDef {
    pub fn new(id: String, application_id: String) -> Self {
        Self {
            id,
            name: String::new(),
            application_id,
            mode: RepeatMode::NoRepeat,
            steps: Vec::new(),
            use_default_delay: true,
            default_delay: DEFAULT_DELAY_MS,
            color: None,
        }
    }

    /// Indices of the steps in `lane` (all steps when not a sequence).
    pub fn lane_indices(&self, lane: Lane) -> Vec<usize> {
        self.steps
            .iter()
            .enumerate()
            .filter(|(_, (l, _))| self.mode != RepeatMode::Sequence || *l == lane)
            .map(|(i, _)| i)
            .collect()
    }
}

/// A validation finding. Blocking issues prevent saving; the others are the
/// agent's warnings, which ask for confirmation (as G HUB does).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    Name(NameError),
    Empty,
    TextTooLong { step: usize, len: usize },
    TextEmpty { step: usize },
    LaunchPath { step: usize },
    KeyUpBeforeDown { step: usize },
    KeyDownNoUp { step: usize },
    MouseUpBeforeDown { step: usize },
    MouseDownNoUp { step: usize },
}

impl Issue {
    pub fn blocking(&self) -> bool {
        !matches!(
            self,
            Self::KeyUpBeforeDown { .. } | Self::KeyDownNoUp { .. } | Self::MouseUpBeforeDown { .. } | Self::MouseDownNoUp { .. }
        )
    }

    pub fn step(&self) -> Option<usize> {
        match *self {
            Self::Name(_) | Self::Empty => None,
            Self::TextTooLong { step, .. }
            | Self::TextEmpty { step }
            | Self::LaunchPath { step }
            | Self::KeyUpBeforeDown { step }
            | Self::KeyDownNoUp { step }
            | Self::MouseUpBeforeDown { step }
            | Self::MouseDownNoUp { step } => Some(step),
        }
    }

    pub fn message(&self) -> SharedString {
        match self {
            Self::Name(NameError::Empty) => t("OGH_MACRO_NAME_REQUIRED"),
            Self::Name(e) => e.message(),
            Self::Empty => t("OGH_MACRO_EMPTY"),
            Self::TextTooLong { len, .. } => t_args(
                "OGH_NAME_TOO_LONG",
                &[("LEN", &len.to_string()), ("MAX", &TEXT_MAX.to_string())],
            ),
            Self::TextEmpty { .. } => t("MACRO_EDITOR_TEXT_PLACEHOLDER"),
            Self::LaunchPath { .. } => t("OGH_PATH_NOT_ABSOLUTE"),
            Self::KeyUpBeforeDown { .. } => t("MACRO_EDITOR_ERROR_KEY_UP_BEFORE_DOWN"),
            Self::KeyDownNoUp { .. } => t("MACRO_EDITOR_ERROR_KEY_DOWN_NO_UP"),
            Self::MouseUpBeforeDown { .. } => t("MACRO_EDITOR_ERROR_MOUSE_BUTTON_UP_BEFORE_DOWN"),
            Self::MouseDownNoUp { .. } => t("MACRO_EDITOR_ERROR_MOUSE_BUTTON_DOWN_NO_UP"),
        }
    }
}

/// Validates a macro. `siblings` are the names of the other macros of the
/// same application.
pub fn validate<'a>(m: &MacroDef, siblings: impl IntoIterator<Item = &'a str>) -> Vec<Issue> {
    let mut issues = Vec::new();
    let name = m.name.trim();
    let len = name.chars().count();
    if name.is_empty() {
        issues.push(Issue::Name(NameError::Empty));
    } else if len > MACRO_NAME_MAX {
        issues.push(Issue::Name(NameError::TooLong { len, max: MACRO_NAME_MAX }));
    } else if siblings.into_iter().any(|s| s.trim().eq_ignore_ascii_case(name)) {
        issues.push(Issue::Name(NameError::Duplicate));
    }
    if m.steps.is_empty() {
        issues.push(Issue::Empty);
    }
    for (step, (_, s)) in m.steps.iter().enumerate() {
        match s {
            Step::Text(text) if text.trim().is_empty() => issues.push(Issue::TextEmpty { step }),
            Step::Text(text) if text.chars().count() > TEXT_MAX => {
                issues.push(Issue::TextTooLong { step, len: text.chars().count() })
            }
            Step::Launch(path) if !validate::is_absolute_path(path.trim()) => issues.push(Issue::LaunchPath { step }),
            _ => {}
        }
    }
    let lanes: &[Lane] = if m.mode == RepeatMode::Sequence { &Lane::ALL } else { &[Lane::Press] };
    for lane in lanes {
        let idx = m.lane_indices(*lane);
        pairing(m, &idx, &mut issues);
    }
    issues
}

/// Key / mouse down-up pairing within one lane.
fn pairing(m: &MacroDef, idx: &[usize], issues: &mut Vec<Issue>) {
    let mut keys: Vec<(String, usize)> = Vec::new();
    let mut buttons: Vec<(MouseBtn, usize)> = Vec::new();
    for &i in idx {
        match &m.steps[i].1 {
            Step::KeyDown(k) => keys.push((k.clone(), i)),
            Step::KeyUp(k) => match keys.iter().rposition(|(d, _)| d == k) {
                Some(pos) => {
                    keys.remove(pos);
                }
                None => issues.push(Issue::KeyUpBeforeDown { step: i }),
            },
            Step::MouseDown(b) => buttons.push((*b, i)),
            Step::MouseUp(b) => match buttons.iter().rposition(|(d, _)| d == b) {
                Some(pos) => {
                    buttons.remove(pos);
                }
                None => issues.push(Issue::MouseUpBeforeDown { step: i }),
            },
            _ => {}
        }
    }
    issues.extend(keys.into_iter().map(|(_, step)| Issue::KeyDownNoUp { step }));
    issues.extend(buttons.into_iter().map(|(_, step)| Issue::MouseDownNoUp { step }));
}

/// G HUB's `abbreviateNumber` for delays: ms, then s ≥ 1000, min ≥ 60 000 and
/// hours ≥ 3 600 000, with one decimal place (trailing `.0` dropped).
pub fn format_delay(ms: u32) -> String {
    let (value, unit) = if ms >= 3_600_000 {
        (ms as f64 / 3_600_000.0, t("MACRO_EDITOR_DELAY_UNITS_HOURS"))
    } else if ms >= 60_000 {
        (ms as f64 / 60_000.0, t("MACRO_EDITOR_DELAY_UNITS_MINUTE"))
    } else if ms >= 1000 {
        (ms as f64 / 1000.0, t("MACRO_EDITOR_DELAY_UNITS_SECOND"))
    } else {
        return format!("{ms} {}", t("MACRO_EDITOR_DELAY_UNITS"));
    };
    let rounded = (value * 10.0).round() / 10.0;
    if rounded.fract() == 0.0 {
        format!("{} {unit}", rounded as u64)
    } else {
        format!("{rounded:.1} {unit}")
    }
}

/// A displayed row: either one step, or a collapsed key/click press
/// (down immediately followed by its up) when key down/up are hidden.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub steps: Vec<usize>,
}

pub fn rows(m: &MacroDef, lane: Lane, show_up_down: bool) -> Vec<Row> {
    let idx = m.lane_indices(lane);
    let mut out = Vec::new();
    let mut i = 0;
    while i < idx.len() {
        let a = idx[i];
        if !show_up_down {
            if let Some(&b) = idx.get(i + 1) {
                let pair = match (&m.steps[a].1, &m.steps[b].1) {
                    (Step::KeyDown(x), Step::KeyUp(y)) => x == y,
                    (Step::MouseDown(x), Step::MouseUp(y)) => x == y,
                    _ => false,
                };
                if pair {
                    out.push(Row { steps: vec![a, b] });
                    i += 2;
                    continue;
                }
            }
        }
        out.push(Row { steps: vec![a] });
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(steps: Vec<Step>) -> MacroDef {
        let mut m = MacroDef::new("m".into(), "a".into());
        m.name = "Combo".into();
        m.steps = steps.into_iter().map(|s| (Lane::Press, s)).collect();
        m
    }

    #[test]
    fn pairing_rules() {
        let ok = mk(vec![Step::KeyDown("A".into()), Step::Delay(50), Step::KeyUp("A".into())]);
        assert!(validate(&ok, []).is_empty());
        let m = mk(vec![Step::KeyUp("A".into()), Step::KeyDown("B".into())]);
        let issues = validate(&m, []);
        assert!(issues.contains(&Issue::KeyUpBeforeDown { step: 0 }));
        assert!(issues.contains(&Issue::KeyDownNoUp { step: 1 }));
        assert!(issues.iter().all(|i| !i.blocking()));
        let m = mk(vec![Step::MouseUp(MouseBtn::Left), Step::MouseDown(MouseBtn::Right)]);
        let issues = validate(&m, []);
        assert!(issues.contains(&Issue::MouseUpBeforeDown { step: 0 }));
        assert!(issues.contains(&Issue::MouseDownNoUp { step: 1 }));
    }

    #[test]
    fn blocking_rules() {
        let mut m = mk(vec![]);
        m.name = "  ".into();
        let issues = validate(&m, []);
        assert!(issues.contains(&Issue::Name(NameError::Empty)));
        assert!(issues.contains(&Issue::Empty));
        let m = mk(vec![Step::Text("x".repeat(151)), Step::Launch("notepad.exe".into())]);
        let issues = validate(&m, ["combo"]);
        assert!(issues.contains(&Issue::Name(NameError::Duplicate)));
        assert!(issues.contains(&Issue::TextTooLong { step: 0, len: 151 }));
        assert!(issues.contains(&Issue::LaunchPath { step: 1 }));
        assert!(issues.iter().all(Issue::blocking));
    }

    #[test]
    fn sequence_lanes_validate_independently() {
        let mut m = mk(vec![]);
        m.mode = RepeatMode::Sequence;
        m.steps = vec![(Lane::Press, Step::KeyDown("A".into())), (Lane::Release, Step::KeyUp("A".into()))];
        let issues = validate(&m, []);
        assert!(issues.contains(&Issue::KeyDownNoUp { step: 0 }));
        assert!(issues.contains(&Issue::KeyUpBeforeDown { step: 1 }));
    }

    #[test]
    fn scroll_step_field_takes_three_digits() {
        assert_eq!(ticks_field("12a34"), "123");
        assert_eq!(ticks_field(" 7 "), "7");
        assert_eq!(parse_ticks("999"), Some(999));
        assert_eq!(parse_ticks("0"), None);
        assert_eq!(parse_ticks(""), None);
        assert_eq!(parse_ticks(&ticks_field("1000")), Some(100), "a fourth digit is never typed");
        for d in WheelDir::ALL {
            let (p, u) = d.wheel();
            assert_eq!(WheelDir::from_wheel(p, u), Some(d));
        }
    }

    #[test]
    fn delays_and_rows() {
        assert_eq!(format_delay(50), "50 ms");
        assert_eq!(format_delay(1500), "1.5 s");
        assert_eq!(format_delay(60_000), "1 min");
        assert_eq!(format_delay(5_400_000), "1.5 hours");
        let m = mk(vec![
            Step::KeyDown("A".into()),
            Step::KeyUp("A".into()),
            Step::Delay(50),
            Step::KeyDown("B".into()),
        ]);
        assert_eq!(rows(&m, Lane::Press, false).len(), 3);
        assert_eq!(rows(&m, Lane::Press, true).len(), 4);
    }
}

#[cfg(test)]
mod color_tests {
    use super::{category_color, group_by_category, hex, MACRO_COLORS};
    use ogh_model::CategoryColor;

    /// F-ASG-24: uncategorised cards first, then categories in order of
    /// first appearance, cards kept in order.
    #[test]
    fn commands_are_grouped_by_category() {
        let rows = vec![
            ("Combat".to_string(), 1),
            (String::new(), 2),
            ("Build".to_string(), 3),
            ("Combat".to_string(), 4),
            (String::new(), 5),
        ];
        assert_eq!(
            group_by_category(rows),
            vec![(String::new(), vec![2, 5]), ("Combat".into(), vec![1, 4]), ("Build".into(), vec![3])]
        );
        assert!(group_by_category::<u8>(Vec::new()).is_empty());
    }

    #[test]
    fn category_colours_and_hex() {
        let colors = vec![
            CategoryColor { tag: "Combat".into(), hex: "#FF0000".into() },
            CategoryColor { tag: "Bad".into(), hex: "red".into() },
        ];
        assert_eq!(category_color(&colors, "Combat"), Some([0xff, 0, 0]));
        assert_eq!(category_color(&colors, "Bad"), None);
        assert_eq!(category_color(&colors, "Other"), None);
        assert_eq!(hex([0, 0xa9, 0xe0]), "#00a9e0");
        let mut seen = MACRO_COLORS.to_vec();
        seen.dedup();
        assert_eq!(seen.len(), MACRO_COLORS.len(), "distinct swatches");
    }
}
