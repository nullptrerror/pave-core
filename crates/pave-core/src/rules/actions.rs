// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! What a file does without being asked to: actions that start when a field gets the focus (WCAG
//! 2.2, 3.2.1) or a new value (3.2.2), and time limits (2.2.1). A field that opens something else
//! when it gets the focus is a failure. A person has to judge the rest: readers may have been told
//! what a field does, and a time limit may be harmless or have an extension.

use crate::collector::IssueCollector;
use crate::context::ValidationContext;
use crate::fasthash::{FastMap, FastSet};
use crate::models::{quoted, Bounds, Occurrence};
use crate::pdf_utils::*;
use crate::rules::annotations::is_type;
use crate::rules::media::FILM;
use lopdf::{Dictionary, Object};

const WCAG: &[&str] = &["wcag"];
const QUALITY: &[&str] = &["quality"];

/// How many events of an object, and how many actions in a row (`/Next`), are read.
const EVENTS: usize = 32;
const ACTIONS: usize = 100;
/// How much is read of a script in a stream, and of all of them.
const SCRIPT_BYTES: usize = 4 << 20;
const ALL_SCRIPT_BYTES: usize = 64 << 20;

/// What starts an action.
#[derive(Clone, Copy, PartialEq)]
enum Start {
    /// A field gets the focus.
    Focus,
    /// The value of a field changes.
    Input,
    Other,
}

/// What starts the actions of a field (ISO 32000-1, Tables 194 and 196). A viewer formats and
/// calculates a value (`/F` and `/C`) after a change.
fn start_of(event: &[u8]) -> Start {
    match event {
        b"Fo" => Start::Focus,
        b"K" | b"V" | b"F" | b"C" => Start::Input,
        _ => Start::Other,
    }
}

/// The types of actions that open something else or send the form, and of those that go to another
/// place (ISO 32000-1, Table 198, and ISO 32000-2, Table 201).
const LEAVING: [&str; 5] = ["GoToE", "GoToR", "Launch", "SubmitForm", "URI"];
const MOVING: [&str; 4] = ["GoTo", "GoToDp", "Named", "Thread"];

/// An action of a type, or a script that calls a function.
#[derive(Clone, Copy)]
enum Act {
    Type(&'static str),
    Call(&'static str),
}

impl std::fmt::Display for Act {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Act::Type(name) => write!(f, "is a {name} action"),
            Act::Call(name) => write!(f, "calls {name}"),
        }
    }
}

/// What an action, and those that follow it, do that a reader may not expect.
#[derive(Clone, Copy, Default)]
struct Effects {
    /// The first action that opens something else or sends the form.
    leaves: Option<Act>,
    /// The first action that goes to another place, or script that may do any of that.
    may_leave: Option<Act>,
    /// The first script that starts a timer.
    timer: Option<Act>,
    /// The first script that beeps, and the first one that plays a film or a sound.
    beep: Option<Act>,
    player: Option<Act>,
}

/// What a script calls: a function that changes where the reader is, and those that start a timer,
/// beep, or play a film or a sound.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Calls {
    moves: Option<&'static str>,
    timer: Option<&'static str>,
    beep: Option<&'static str>,
    player: Option<&'static str>,
}

/// The functions and the property that open something else, send the form, or move the focus or the
/// view (ISO 21757-1, ECMAScript for PDF).
const MOVES: [&str; 13] = [
    "closeDoc",
    "execMenuItem",
    "getURL",
    "gotoNamedDest",
    "launchURL",
    "mailDoc",
    "mailForm",
    "mailMsg",
    "newDoc",
    "openDoc",
    "pageNum",
    "setFocus",
    "submitForm",
];
const TIMERS: [&str; 2] = ["setInterval", "setTimeOut"];
const BEEPS: [&str; 1] = ["beep"];
const PLAYERS: [&str; 3] = ["createPlayer", "openPlayer", "startPlayer"];

/// Reads what `code` calls. Comments, texts in quotation marks and definitions do not count. What
/// a function of the document does is not followed.
fn calls_of(code: &[u8]) -> Calls {
    let is_word = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$');
    let is_line_end = |byte: &u8| matches!(byte, b'\r' | b'\n');
    let length = |from: &[u8], is_in: &dyn Fn(&u8) -> bool| {
        from.iter().position(|b| !is_in(b)).unwrap_or(from.len())
    };
    let mut calls = Calls::default();
    let mut last_word: &[u8] = b"";
    let mut rest = code;
    while let Some(&first) = rest.first() {
        let read = match first {
            b'/' if rest.starts_with(b"//") => length(rest, &|b| !is_line_end(b)),
            b'/' if rest.starts_with(b"/*") => {
                let end = rest[2..].windows(2).position(|two| two == b"*/");
                end.map_or(rest.len(), |end| end + 4)
            }
            b'"' | b'\'' => {
                // A text ends with its line at the latest, so one that is not a text does no harm.
                let mut end = 1;
                while end < rest.len() && rest[end] != first && !is_line_end(&rest[end]) {
                    end += if rest[end] == b'\\' { 2 } else { 1 };
                }
                (end + 1).min(rest.len())
            }
            _ if is_word(&first) => {
                let (word, after) = rest.split_at(length(rest, &is_word));
                let after = after.trim_ascii_start();
                let is_named = |name: &&&str| name.as_bytes() == word;
                let is_used = if word == b"pageNum" {
                    let sets = after.starts_with(b"=") && !after.starts_with(b"==");
                    sets || [b"++", b"--", b"+=", b"-="]
                        .iter()
                        .any(|sign| after.starts_with(*sign))
                } else {
                    after.starts_with(b"(") && last_word != b"function"
                };
                if is_used {
                    calls.moves = calls.moves.or(MOVES.iter().find(is_named).copied());
                    calls.timer = calls.timer.or(TIMERS.iter().find(is_named).copied());
                    calls.beep = calls.beep.or(BEEPS.iter().find(is_named).copied());
                    calls.player = calls.player.or(PLAYERS.iter().find(is_named).copied());
                }
                last_word = word;
                word.len()
            }
            _ => 1,
        };
        rest = &rest[read..];
    }
    calls
}

/// A script as bytes. Letters beyond ASCII do not matter.
fn code_of(text: &[u8]) -> Vec<u8> {
    let units = |bytes: &[u8], unit: fn([u8; 2]) -> u16| -> Vec<u8> {
        let units = bytes.as_chunks::<2>().0.iter().map(|two| unit(*two));
        units
            .map(|unit| u8::try_from(unit).unwrap_or(b'?'))
            .collect()
    };
    match text {
        [0xFE, 0xFF, rest @ ..] => units(rest, u16::from_be_bytes),
        [0xFF, 0xFE, rest @ ..] => units(rest, u16::from_le_bytes),
        _ => text.to_vec(),
    }
}

struct Actions<'c, 'a> {
    ctx: &'c ValidationContext<'a>,
    /// What has been read of scripts and of actions. Fields often share one.
    scripts: FastMap<*const Object, Calls>,
    effects: FastMap<*const Object, Effects>,
    /// How many bytes of scripts in streams may still be read.
    budget: usize,
    /// The fields whose actions have been judged. The widgets of a field share them.
    fields: FastSet<*const Dictionary>,
}

impl<'a> Actions<'_, 'a> {
    fn calls(&mut self, action: &'a Dictionary) -> Calls {
        let Some(script) = get_dict_entry(self.ctx.doc, action, b"JS") else {
            return Calls::default();
        };
        if let Some(calls) = self.scripts.get(&std::ptr::from_ref(script)) {
            return *calls;
        }
        let calls = match script {
            Object::String(text, _) => calls_of(&code_of(text)),
            Object::Stream(stream) => {
                let text = decompress_stream(stream, SCRIPT_BYTES.min(self.budget));
                // One that is too long takes as much time as one that is not.
                let read = text.as_ref().map_or(SCRIPT_BYTES, Vec::len);
                self.budget = self.budget.saturating_sub(read);
                text.map_or(Calls::default(), |text| calls_of(&code_of(&text)))
            }
            _ => Calls::default(),
        };
        self.scripts.insert(script, calls);
        calls
    }

    /// What `first` and the actions after it do (ISO 32000-1, 12.6.2 and 12.6.4).
    fn effects(&mut self, first: &'a Object) -> Effects {
        let doc = self.ctx.doc;
        let mut effects = Effects::default();
        let Some(first) = resolve(doc, first) else {
            return effects;
        };
        if let Some(effects) = self.effects.get(&std::ptr::from_ref(first)) {
            return *effects;
        }
        let mut stack = vec![first];
        let mut seen = FastSet::default();
        while let Some(object) = stack.pop() {
            let Some(action) = get_dict(doc, object) else {
                // `/Next` holds one action or an array of them.
                let actions = get_array(doc, object).into_iter().flatten();
                let actions = actions.filter(|action| get_dict(doc, action).is_some());
                stack.extend(actions.take(ACTIONS).collect::<Vec<_>>().into_iter().rev());
                continue;
            };
            if seen.len() == ACTIONS || !seen.insert(std::ptr::from_ref(action)) {
                continue;
            }
            stack.extend(action.get_opt(b"Next"));
            let kind = get_dict_entry(doc, action, b"S").and_then(|s| s.as_name().ok());
            let Some(kind) = kind else { continue };
            let is_kind = |name: &&&str| name.as_bytes() == kind;
            let known =
                |types: &'static [&str]| types.iter().find(is_kind).map(|name| Act::Type(name));
            effects.leaves = effects.leaves.or(known(&LEAVING));
            effects.may_leave = effects.may_leave.or(known(&MOVING));
            if kind == b"JavaScript" {
                let calls = self.calls(action);
                effects.may_leave = effects.may_leave.or(calls.moves.map(Act::Call));
                effects.timer = effects.timer.or(calls.timer.map(Act::Call));
                effects.beep = effects.beep.or(calls.beep.map(Act::Call));
                effects.player = effects.player.or(calls.player.map(Act::Call));
            }
        }
        self.effects.insert(first, effects);
        effects
    }

    /// Judges the action `first`, which is called `name` in the report.
    fn judge(
        &mut self,
        start: Start,
        name: &str,
        first: &'a Object,
        place: impl Fn() -> Occurrence,
        collector: &mut IssueCollector,
    ) {
        let effects = self.effects(first);
        let about = |act: Act| place().about(format!("{name} {act}"));
        if let Some(act) = effects.timer {
            collector.add_issue(
                "time-limit/script",
                "Script starts a timer, which may be a time limit or make something flicker",
                "warning",
                QUALITY,
                about(act),
            );
        }
        let is_part_1 = self.ctx.part == 1;
        if let Some(act) = effects.beep {
            collector.add_issue(
                "media/beep",
                "Script beeps; a person has to check that something else says the same",
                "warning",
                if is_part_1 { &["pdfua"] } else { QUALITY },
                about(act),
            );
        }
        if let Some(act) = effects.player {
            collector.add_issue(
                "media/film",
                FILM,
                "warning",
                if is_part_1 { &["pdfua", "wcag"] } else { WCAG },
                about(act),
            );
        }
        match (start, effects.leaves, effects.may_leave) {
            (Start::Other, ..) => {}
            (Start::Focus, Some(act), _) => collector.add_issue(
                "change-on-focus/leaves",
                "Field opens something else or sends the form as soon as it gets the focus",
                "failed",
                WCAG,
                about(act),
            ),
            (Start::Focus, None, Some(act)) => collector.add_issue(
                "change-on-focus/unexpected",
                "Field may take readers to another place as soon as it gets the focus",
                "warning",
                QUALITY,
                about(act),
            ),
            (Start::Focus, None, None) => collector.record_pass_of("change-on-focus", WCAG),
            (Start::Input, Some(act), _) | (Start::Input, None, Some(act)) => collector.add_issue(
                "change-on-input/unexpected",
                "Field may take readers to another place when its value changes",
                "warning",
                QUALITY,
                about(act),
            ),
            (Start::Input, None, None) => {}
        }
    }

    /// Judges the actions for events in the `/AA` of `owner`.
    fn judge_events(
        &mut self,
        owner: &'a Dictionary,
        start: impl Fn(&[u8]) -> Start,
        place: impl Fn() -> Occurrence,
        collector: &mut IssueCollector,
    ) {
        let doc = self.ctx.doc;
        let events = get_dict_entry(doc, owner, b"AA").and_then(|events| get_dict(doc, events));
        for (event, action) in events
            .into_iter()
            .flat_map(|events| events.iter().take(EVENTS))
        {
            let name: String = String::from_utf8_lossy(event).chars().take(20).collect();
            let name = format!("/AA /{name}");
            self.judge(start(event), &name, action, &place, collector);
        }
    }

    /// Judges the actions of a widget and of the fields above it.
    fn judge_field(
        &mut self,
        widget: &'a Dictionary,
        place: impl Fn() -> Occurrence,
        collector: &mut IssueCollector,
    ) {
        const READ_ONLY: i64 = 1;
        const PUSH_BUTTON: i64 = 1 << 16;
        const HIDDEN: i64 = 1 << 1;
        const NO_VIEW: i64 = 1 << 5;
        let doc = self.ctx.doc;
        let number = |entry: Option<&Object>| entry.and_then(|n| n.as_i64().ok()).unwrap_or(0);
        let flags = number(inherited_field_entry(doc, widget, b"Ff"));
        let is_hidden = number(get_dict_entry(doc, widget, b"F")) & (HIDDEN | NO_VIEW) != 0;
        let is_idle = is_hidden || flags & READ_ONLY != 0;
        let kind = inherited_field_entry(doc, widget, b"FT").and_then(|kind| kind.as_name().ok());
        // A click on a check box or a radio button changes its value.
        let is_toggle = kind == Some(b"Btn") && flags & PUSH_BUTTON == 0;
        let start = |event: &[u8]| match event {
            _ if is_idle => Start::Other,
            b"A" | b"D" | b"U" if is_toggle => Start::Input,
            _ => start_of(event),
        };
        if let Some(action) = widget.get_opt(b"A") {
            self.judge(start(b"A"), "/A", action, &place, collector);
        }
        for field in field_levels(doc, widget) {
            if !self.fields.insert(field) {
                break;
            }
            self.judge_events(field, start, &place, collector);
        }
    }
}

pub fn check_actions(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let doc = ctx.doc;
    let mut actions = Actions {
        ctx,
        scripts: FastMap::default(),
        effects: FastMap::default(),
        budget: ALL_SCRIPT_BYTES,
        fields: FastSet::default(),
    };
    let other = |_: &[u8]| Start::Other;
    let document = Occurrence::document;
    if let Some(action) = ctx.catalog.get_opt(b"OpenAction") {
        actions.judge(Start::Other, "/OpenAction", action, document, collector);
    }
    actions.judge_events(ctx.catalog, other, document, collector);
    for (name, action) in name_tree(doc, ctx.catalog, b"JavaScript") {
        let name = get_str(&Object::string_literal(name)).unwrap_or_default();
        let name = format!("Document script {}", quoted(&name));
        actions.judge(Start::Other, &name, action, document, collector);
    }
    for (&number, &id) in &ctx.pages {
        let Some(page) = doc.get_object(id).ok().and_then(|page| get_dict(doc, page)) else {
            continue;
        };
        let on_page = || Occurrence::page(number);
        let shown_for = get_dict_entry(doc, page, b"Dur").and_then(get_number);
        if let Some(seconds) = shown_for.filter(|seconds| *seconds >= 0.0) {
            collector.add_issue(
                "time-limit/page",
                "Presentation goes on to the next page by itself (/Dur)",
                "warning",
                QUALITY,
                on_page().about(format!("After {seconds} s")),
            );
        }
        actions.judge_events(page, other, on_page, collector);
        for annotation in ctx.page_annotations(page) {
            let Some(annotation) = get_dict(doc, annotation) else {
                continue;
            };
            let place = || {
                let rect = get_dict_entry(doc, annotation, b"Rect");
                let bounds = rect.and_then(|rect| get_rect_resolved(doc, rect));
                let bounds = bounds.map(|r| Bounds::new(r[0], r[1], r[2], r[3]));
                Occurrence::at(Some(number), bounds)
            };
            if is_type(doc, annotation, b"Widget") {
                actions.judge_field(annotation, place, collector);
                continue;
            }
            if let Some(action) = annotation.get_opt(b"A") {
                actions.judge(Start::Other, "/A", action, place, collector);
            }
            actions.judge_events(annotation, other, place, collector);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_are_read_from_scripts() {
        let moves = |code: &str| calls_of(code.as_bytes()).moves;
        assert_eq!(moves("this.submitForm({cURL: \"x\"});"), Some("submitForm"));
        assert_eq!(moves("getField('b') . setFocus ()"), Some("setFocus"));
        assert_eq!(moves("this.pageNum = 3"), Some("pageNum"));
        assert_eq!(moves("this.pageNum++"), Some("pageNum"));
        assert_eq!(moves("'don\\'t'; app.launchURL(u)"), Some("launchURL"));
        assert_eq!(moves("r = /[\"]/\napp.launchURL(u)"), Some("launchURL"));
        for harmless in [
            "",
            "'",
            "/*",
            "AFNumber_Format(2, 0, 0, 0, \"\", true);",
            "if (this.pageNum == 3) event.rc = false;",
            "// this.submitForm()\r/* app.launchURL(x) */ '\\",
            "app.alert(\"do not call submitForm()\")",
            "function getURL(x) { return x; }",
            "mysubmitForm()",
            "var submitForm = 1",
        ] {
            assert_eq!(
                calls_of(harmless.as_bytes()),
                Calls::default(),
                "{harmless}"
            );
        }
        let timer = calls_of(b"t = app.setTimeOut('this.closeDoc()', 20000)");
        let expected = Calls {
            timer: Some("setTimeOut"),
            ..Calls::default()
        };
        assert_eq!(timer, expected);
        let sounds = calls_of(b"app.beep(3); app.media.openPlayer({ rendition: r });");
        let expected = Calls {
            beep: Some("beep"),
            player: Some("openPlayer"),
            ..Calls::default()
        };
        assert_eq!(sounds, expected);
    }

    #[test]
    fn scripts_can_be_in_utf_16() {
        let code = "é app.setInterval(f, 5)";
        let big = [&[0xFE, 0xFF][..], &units(code, u16::to_be_bytes)].concat();
        let little = [&[0xFF, 0xFE][..], &units(code, u16::to_le_bytes)].concat();
        for text in [code.as_bytes(), &big, &little] {
            assert_eq!(calls_of(&code_of(text)).timer, Some("setInterval"));
        }
    }

    fn units(text: &str, bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
        text.encode_utf16().flat_map(bytes).collect()
    }
}
