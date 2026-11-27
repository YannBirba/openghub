//! F-LUA-03: Lua syntax highlighting for the script editor, without
//! tree-sitter. A small hand-written lexer colours keywords, strings,
//! comments, numbers and the G HUB API functions.
//!
//! The lexer works line by line: each line remembers the lexer state at its
//! start (inside a long string / long comment or not) and its tokens, with
//! offsets relative to the line. An edit re-lexes from the first edited line
//! and stops as soon as a following line starts in the same state as before,
//! so typing costs a few lines, not the whole script. Painting only reads the
//! tokens of the lines the editor asks for (the visible ones).

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, InputHighlighterFactory, Rope,
    RopeExt,
};
use gpui_kit::{Context, FontStyle, HighlightStyle, SharedString, Window};

use crate::theme::color;

/// Language name the editor is created with.
pub const LANGUAGE: &str = "lua";

/// Lua reserved words.
const KEYWORDS: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "for", "function", "goto", "if", "in", "local", "not", "or",
    "repeat", "return", "then", "until", "while",
];

/// Literal constants, coloured like numbers.
const CONSTANTS: &[&str] = &["false", "nil", "true"];

/// Functions the script runtime provides (`ogh-agent` `script_runtime.rs`,
/// prelude included), including the ones it only logs as unsupported.
const API_FUNCTIONS: &[&str] = &[
    "AbortMacro",
    "ClearLog",
    "DecrementMouseSpeed",
    "EnablePrimaryMouseButtonEvents",
    "GetDate",
    "GetMKeyState",
    "GetMousePosition",
    "GetMouseSpeed",
    "GetRunningTime",
    "IncrementMouseSpeed",
    "IsKeyLockOn",
    "IsModifierPressed",
    "IsMouseButtonPressed",
    "MoveMouseRelative",
    "MoveMouseTo",
    "MoveMouseToVirtual",
    "MoveMouseWheel",
    "OnEvent",
    "OutputDebugMessage",
    "OutputLogMessage",
    "PlayMacro",
    "PressAndReleaseKey",
    "PressAndReleaseMouseButton",
    "PressKey",
    "PressMacro",
    "PressMouseButton",
    "ReleaseKey",
    "ReleaseMacro",
    "ReleaseMouseButton",
    "SetBacklightColor",
    "SetMKeyState",
    "SetMouseDPITable",
    "SetMouseDPITableIndex",
    "SetMouseSpeed",
    "Sleep",
];

/// What a token is, for its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Keyword,
    String,
    Comment,
    Number,
    Api,
}

/// Lexer state at a line boundary: long brackets are the only constructs
/// spanning lines. The level is the number of `=` in the bracket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Normal,
    LongString(usize),
    LongComment(usize),
}

/// A coloured byte range of one line, relative to the line start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

/// Level of a long bracket opening `[=*[` at `i`, if there is one.
fn long_open(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i) != Some(&b'[') {
        return None;
    }
    let level = b[i + 1..].iter().take_while(|&&c| c == b'=').count();
    (b.get(i + 1 + level) == Some(&b'[')).then_some(level)
}

/// End (exclusive) of the long bracket closing `]=*]` of `level` searched
/// from `from`, if it is on this line.
fn long_close(b: &[u8], from: usize, level: usize) -> Option<usize> {
    let mut i = from;
    while i < b.len() {
        if b[i] == b']' {
            let eq = b[i + 1..].iter().take_while(|&&c| c == b'=').count();
            if eq == level && b.get(i + 1 + eq) == Some(&b']') {
                return Some(i + eq + 2);
            }
            i += 1 + eq;
        } else {
            i += 1;
        }
    }
    None
}

/// Lexes one line (without its line break) starting in `state`; appends its
/// tokens to `out` and returns the state at the start of the next line.
pub fn lex_line(line: &str, state: State, out: &mut Vec<Token>) -> State {
    let b = line.as_bytes();
    let mut i = 0;
    // Continue a long bracket opened on a previous line.
    match state {
        State::Normal => {}
        State::LongString(level) | State::LongComment(level) => {
            let kind = if matches!(state, State::LongString(_)) { Kind::String } else { Kind::Comment };
            match long_close(b, 0, level) {
                Some(end) => {
                    if end > 0 {
                        out.push(Token { start: 0, end, kind });
                    }
                    i = end;
                }
                None => {
                    if !b.is_empty() {
                        out.push(Token { start: 0, end: b.len(), kind });
                    }
                    return state;
                }
            }
        }
    }
    while i < b.len() {
        let c = b[i];
        let start = i;
        if c == b'-' && b.get(i + 1) == Some(&b'-') {
            if let Some(level) = long_open(b, i + 2) {
                match long_close(b, i + 4 + level, level) {
                    Some(end) => {
                        out.push(Token { start, end, kind: Kind::Comment });
                        i = end;
                        continue;
                    }
                    None => {
                        out.push(Token { start, end: b.len(), kind: Kind::Comment });
                        return State::LongComment(level);
                    }
                }
            }
            out.push(Token { start, end: b.len(), kind: Kind::Comment });
            return State::Normal;
        }
        if let Some(level) = long_open(b, i) {
            match long_close(b, i + 2 + level, level) {
                Some(end) => {
                    out.push(Token { start, end, kind: Kind::String });
                    i = end;
                    continue;
                }
                None => {
                    out.push(Token { start, end: b.len(), kind: Kind::String });
                    return State::LongString(level);
                }
            }
        }
        if c == b'"' || c == b'\'' {
            i += 1;
            while i < b.len() {
                match b[i] {
                    b'\\' => i += 2,
                    q if q == c => {
                        i += 1;
                        break;
                    }
                    _ => i += 1,
                }
            }
            // An unterminated string (or a trailing `\`) ends with the line.
            i = i.min(b.len());
            out.push(Token { start, end: i, kind: Kind::String });
            continue;
        }
        if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let hex = c == b'0' && matches!(b.get(i + 1), Some(b'x' | b'X'));
            let exponent: &[u8] = if hex { b"pP" } else { b"eE" };
            i += if hex { 2 } else { 1 };
            while i < b.len() {
                let d = b[i];
                if exponent.contains(&d) && matches!(b.get(i + 1), Some(b'+' | b'-')) {
                    i += 2;
                } else if d.is_ascii_alphanumeric() || d == b'.' || d == b'_' {
                    i += 1;
                } else {
                    break;
                }
            }
            out.push(Token { start, end: i, kind: Kind::Number });
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if KEYWORDS.contains(&word) {
                Some(Kind::Keyword)
            } else if CONSTANTS.contains(&word) {
                Some(Kind::Number)
            } else if API_FUNCTIONS.contains(&word) {
                Some(Kind::Api)
            } else {
                None
            };
            if let Some(kind) = kind {
                out.push(Token { start, end: i, kind });
            }
            continue;
        }
        i += 1;
    }
    State::Normal
}

/// Lexing result of one line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Line {
    /// Lexer state at the start of the line.
    start: State,
    tokens: Vec<Token>,
}

/// Highlighter installed into the script editor's [`EditorState`].
#[derive(Default)]
pub struct LuaHighlighter {
    /// Text the lines were lexed from (a cheap shared copy).
    text: Rope,
    lines: Vec<Line>,
    /// Reused buffer for the text of a line.
    buf: String,
}

/// Text of line `row` (no line break) into `buf`.
fn line_text<'a>(text: &Rope, row: usize, buf: &'a mut String) -> &'a str {
    buf.clear();
    for chunk in text.slice_line(row).chunks() {
        buf.push_str(chunk);
    }
    let line: &'a str = buf.as_str();
    line.strip_suffix('\r').unwrap_or(line)
}

impl LuaHighlighter {
    /// Lexes line `row` of `text` starting in `state`.
    fn lex_row(&mut self, text: &Rope, row: usize, state: State) -> (Line, State) {
        let mut tokens = Vec::new();
        let next = lex_line(line_text(text, row, &mut self.buf), state, &mut tokens);
        (Line { start: state, tokens }, next)
    }

    /// Lexes the whole text.
    fn relex_all(&mut self, text: &Rope) {
        let count = text.lines_len();
        let mut lines = Vec::with_capacity(count);
        let mut state = State::Normal;
        for row in 0..count {
            let (line, next) = self.lex_row(text, row, state);
            lines.push(line);
            state = next;
        }
        self.lines = lines;
    }

    /// Re-lexes the lines `edit` touched, then the following ones until a
    /// line starts in the state it had before. Returns false when the edit
    /// does not fit the lines kept (the caller then lexes everything).
    fn relex_edit(&mut self, edit: &InputEdit, text: &Rope) -> bool {
        let old_count = self.lines.len();
        let new_count = text.lines_len();
        if old_count == 0 {
            return false;
        }
        let len = text.len();
        let start_row = text.offset_to_point(edit.start_byte.min(len)).row;
        let new_end_row = text.offset_to_point(edit.new_end_byte.min(len)).row;
        let delta = new_count as isize - old_count as isize;
        let old_end_row = new_end_row as isize - delta;
        if start_row >= old_count || old_end_row < start_row as isize || old_end_row >= old_count as isize {
            return false;
        }
        let mut old = std::mem::take(&mut self.lines).into_iter();
        let mut lines: Vec<Line> = Vec::with_capacity(new_count);
        lines.extend(old.by_ref().take(start_row));
        let mut state = old.next().map(|l| l.start).unwrap_or_default();
        // Old lines replaced by the edit (the first one is already consumed).
        let _ = old.by_ref().take(usize::try_from(old_end_row).unwrap_or(0) - start_row).count();
        for row in start_row..new_count {
            if row > new_end_row {
                // `old` now yields the old line matching `row`; its text is
                // unchanged, so the same start state means the same tokens
                // for it and every line after.
                let Some(prev) = old.next() else { break };
                if prev.start == state {
                    lines.push(prev);
                    lines.extend(old);
                    break;
                }
            }
            let (line, next) = self.lex_row(text, row, state);
            lines.push(line);
            state = next;
        }
        self.lines = lines;
        self.lines.len() == new_count
    }

    /// Byte ranges and kinds of the tokens intersecting `range`, absolute.
    fn tokens_in(&self, range: Range<usize>) -> impl Iterator<Item = (Range<usize>, Kind)> + '_ {
        let first = self.text.offset_to_point(range.start.min(self.text.len())).row;
        self.lines
            .iter()
            .enumerate()
            .skip(first)
            .map(|(row, line)| (self.text.line_start_offset(row), line))
            .take_while(move |(line_start, _)| *line_start < range.end)
            .flat_map(|(line_start, line)| {
                line.tokens.iter().map(move |t| (line_start + t.start..line_start + t.end, t.kind))
            })
    }
}

/// Style of a token kind, from the app theme.
fn style(kind: Kind) -> HighlightStyle {
    let (c, italic) = match kind {
        Kind::Keyword => (color::accent(), false),
        Kind::String => (color::success(), false),
        Kind::Comment => (color::text_muted(), true),
        Kind::Number => (color::warning(), false),
        Kind::Api => (color::danger(), false),
    };
    HighlightStyle { color: Some(c), font_style: italic.then_some(FontStyle::Italic), ..Default::default() }
}

/// Ordered runs fully covering `range`: token styles, default between them.
fn runs(
    tokens: impl Iterator<Item = (Range<usize>, Kind)>,
    range: &Range<usize>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut out = Vec::new();
    let mut pos = range.start;
    for (r, kind) in tokens {
        let start = r.start.max(pos);
        let end = r.end.min(range.end);
        if start >= range.end {
            break;
        }
        if start >= end {
            continue;
        }
        if start > pos {
            out.push((pos..start, HighlightStyle::default()));
        }
        out.push((start..end, style(kind)));
        pos = end;
    }
    if pos < range.end || out.is_empty() {
        out.push((pos..range.end, HighlightStyle::default()));
    }
    out
}

impl InputHighlighter for LuaHighlighter {
    fn language(&self) -> SharedString {
        LANGUAGE.into()
    }

    fn update(
        &mut self,
        edit: Option<InputEdit>,
        text: &Rope,
        _folding: bool,
        _window: &mut Window,
        _cx: &mut Context<EditorState>,
    ) {
        if !edit.is_some_and(|e| self.relex_edit(&e, text)) {
            self.relex_all(text);
        }
        self.text = text.clone();
    }

    fn styles(&self, range: &Range<usize>, _: &dyn HighlightStyleResolver) -> Vec<(Range<usize>, HighlightStyle)> {
        runs(self.tokens_in(range.clone()), range)
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

/// Factory for [`EditorState::set_highlighter_factory`]: the Lua lexer for
/// [`LANGUAGE`], nothing for other languages.
pub fn factory() -> InputHighlighterFactory {
    Rc::new(|language| (language == LANGUAGE).then(|| Box::new(LuaHighlighter::default()) as Box<dyn InputHighlighter>))
}

#[cfg(test)]
mod tests {
    use super::{lex_line, runs, InputEdit, Kind, LuaHighlighter, Rope, RopeExt, State, Token};

    fn lex(line: &str, state: State) -> (Vec<(&str, Kind)>, State) {
        let mut out = Vec::new();
        let next = lex_line(line, state, &mut out);
        (out.iter().map(|t: &Token| (&line[t.start..t.end], t.kind)).collect(), next)
    }

    #[test]
    fn keywords_api_and_numbers() {
        let (t, s) = lex("local x = 0x1F + 3.5e-2 if true then PressKey(\"a\") end", State::Normal);
        assert_eq!(
            t,
            vec![
                ("local", Kind::Keyword),
                ("0x1F", Kind::Number),
                ("3.5e-2", Kind::Number),
                ("if", Kind::Keyword),
                ("true", Kind::Number),
                ("then", Kind::Keyword),
                ("PressKey", Kind::Api),
                ("\"a\"", Kind::String),
                ("end", Kind::Keyword),
            ]
        );
        assert_eq!(s, State::Normal);
        // Identifiers containing keywords or API names are plain.
        assert!(lex("endx = PressKeys _if x1", State::Normal).0.is_empty());
    }

    #[test]
    fn strings_and_escapes() {
        let (t, _) = lex(r#"a = 'it\'s' .. "x\"y" .. "open"#, State::Normal);
        assert_eq!(t, vec![(r"'it\'s'", Kind::String), (r#""x\"y""#, Kind::String), ("\"open", Kind::String)]);
        let (t, _) = lex("s = \"--not a comment\"", State::Normal);
        assert_eq!(t, vec![("\"--not a comment\"", Kind::String)]);
    }

    #[test]
    fn comments() {
        let (t, s) = lex("x = 1 -- note 'q' end", State::Normal);
        assert_eq!(t, vec![("1", Kind::Number), ("-- note 'q' end", Kind::Comment)]);
        assert_eq!(s, State::Normal);
        let (t, s) = lex("--[==[ a ]] ]==] do", State::Normal);
        assert_eq!(t, vec![("--[==[ a ]] ]==]", Kind::Comment), ("do", Kind::Keyword)]);
        assert_eq!(s, State::Normal);
        // `x - -1` is arithmetic, not a comment.
        assert_eq!(lex("x - -1", State::Normal).0, vec![("1", Kind::Number)]);
    }

    #[test]
    fn long_brackets_span_lines() {
        let (t, s) = lex("x = [[ first", State::Normal);
        assert_eq!(t, vec![("[[ first", Kind::String)]);
        assert_eq!(s, State::LongString(0));
        let (t, s) = lex("still ]=] in", s);
        assert_eq!(t, vec![("still ]=] in", Kind::String)]);
        let (t, s) = lex("last]] return", s);
        assert_eq!(t, vec![("last]]", Kind::String), ("return", Kind::Keyword)]);
        assert_eq!(s, State::Normal);
        let (_, s) = lex("--[=[ start", State::Normal);
        assert_eq!(s, State::LongComment(1));
        let (t, s) = lex("", s);
        assert!(t.is_empty());
        assert_eq!(s, State::LongComment(1));
        // Indexing with `[` is not a long bracket.
        assert_eq!(lex("t[ [=x", State::Normal), (vec![], State::Normal));
    }

    #[test]
    fn runs_cover_the_range() {
        let tokens = vec![(2..4, Kind::Keyword), (6..9, Kind::String), (12..20, Kind::Comment)];
        let r = runs(tokens.into_iter(), &(3..14));
        let ranges: Vec<_> = r.iter().map(|(r, _)| r.clone()).collect();
        assert_eq!(ranges, vec![3..4, 4..6, 6..9, 9..12, 12..14]);
        assert!(r[1].1.color.is_none() && r[0].1.color.is_some());
        assert_eq!(runs(std::iter::empty(), &(5..5)).len(), 1);
    }

    /// Applies `new` at `range` of `old` the way the editor reports it.
    fn edit(old: &str, range: std::ops::Range<usize>, new: &str) -> (InputEdit, Rope) {
        let before = Rope::from(old);
        let mut text = old.to_owned();
        text.replace_range(range.clone(), new);
        let after = Rope::from(text.as_str());
        let edit = InputEdit {
            start_byte: range.start,
            old_end_byte: range.end,
            new_end_byte: range.start + new.len(),
            start_position: before.offset_to_point(range.start),
            old_end_position: before.offset_to_point(range.end),
            new_end_position: after.offset_to_point(range.start + new.len()),
        };
        (edit, after)
    }

    /// Incremental re-lexing gives the same lines as lexing from scratch.
    #[test]
    fn incremental_matches_full() {
        let base = "local a = 1\nPressKey('x')\n--[[ c\nstill ]]\nreturn a\n";
        let cases: &[(std::ops::Range<usize>, &str)] = &[
            (6..6, "b"),
            (0..0, "--[["),
            (12..12, "\n\n"),
            (11..26, ""),
            (27..33, "x = [[ "),
            (base.len()..base.len(), "end"),
            (0..base.len(), ""),
        ];
        for (range, new) in cases {
            let mut inc = LuaHighlighter::default();
            let start = Rope::from(base);
            inc.relex_all(&start);
            let (e, after) = edit(base, range.clone(), new);
            assert!(inc.relex_edit(&e, &after), "edit {range:?} fell back to a full lex");
            let mut full = LuaHighlighter::default();
            full.relex_all(&after);
            assert_eq!(inc.lines, full.lines, "edit {range:?} -> {new:?}");
        }
    }

    #[test]
    fn styles_use_absolute_offsets() {
        let mut h = LuaHighlighter::default();
        let text = Rope::from("x = 1\nif y then end");
        h.relex_all(&text);
        h.text = text;
        let found: Vec<_> = h.tokens_in(6..18).collect();
        assert_eq!(found, vec![(6..8, Kind::Keyword), (11..15, Kind::Keyword), (16..19, Kind::Keyword)]);
    }
}
