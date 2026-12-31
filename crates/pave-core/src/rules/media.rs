// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Films and sounds. A media clip data dictionary needs a content type (`/CT`, Matterhorn 28-014)
//! and alternate text (`/Alt`, Matterhorn 28-015; ISO 14289-1, 7.18.6.2).
//!
//! Only a person can judge what a film or a sound tells: whether there is another form of it
//! (Matterhorn 05-001 and 05-002; WCAG 2.2, 1.2), whether it flickers (Matterhorn 03-002; WCAG
//! 2.2, 2.3.1), and whether readers can stop one that starts by itself (1.4.2 and 2.2.2). The
//! report says where they are.

use crate::collector::IssueCollector;
use crate::context::ValidationContext;
use crate::fasthash::FastSet;
use crate::models::{quoted, Bounds, Occurrence};
use crate::pdf_utils::*;
use lopdf::{Dictionary, Document, Object};

const UA: &[&str] = &["pdfua"];

/// What the report says of each film.
pub(super) const FILM: &str = "Film; a person has to check that it has captions and a description, and that nothing in it flickers";

/// How many configurations are read of a RichMedia annotation.
const CONFIGURATIONS: usize = 100;

/// The dictionaries between an annotation and the media it plays (ISO 32000-1, 12.6.4.13 and
/// 13.2).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Node {
    /// An action, and whether it starts by itself.
    Action(bool),
    Rendition,
    Clip,
    /// A node of the name tree that lists the document's renditions.
    RenditionNames,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Medium {
    Film,
    Sound,
}

/// What a file is, by its content type or else by the end of its name. One that says neither may
/// have pictures.
fn medium_of(content_type: &str, file: &str) -> Medium {
    const SOUNDS: [&str; 13] = [
        "aac", "aif", "aiff", "au", "flac", "m4a", "mid", "midi", "mp3", "oga", "ogg", "wav", "wma",
    ];
    let starts = |start: &str| {
        let content_type = content_type.trim_start().as_bytes();
        let first = content_type.get(..start.len());
        first.is_some_and(|first| first.eq_ignore_ascii_case(start.as_bytes()))
    };
    let end = file.rsplit_once('.').map_or("", |(_, end)| end.trim_end());
    let is_sound = SOUNDS.iter().any(|sound| end.eq_ignore_ascii_case(sound));
    if starts("audio/") || !starts("video/") && is_sound {
        Medium::Sound
    } else {
        Medium::Film
    }
}

/// The name in a file specification (ISO 32000-1, 7.11).
fn file_name(doc: &Document, file: &Object) -> Option<String> {
    let Some(file) = get_dict(doc, file) else {
        return get_str(resolve(doc, file)?);
    };
    let name = |key: &[u8]| get_dict_entry(doc, file, key).and_then(get_str);
    name(b"UF").or_else(|| name(b"F"))
}

/// Whether an action plays something. Others pause it or stop it.
fn plays(doc: &Document, action: &Dictionary, kind: &[u8]) -> bool {
    let operation = |key: &[u8]| get_dict_entry(doc, action, key);
    match kind {
        b"Rendition" => operation(b"OP").is_some_and(|op| matches!(op.as_i64(), Ok(0 | 4))),
        b"Movie" => {
            operation(b"Operation").is_none_or(|op| op.as_name().is_ok_and(|op| op == b"Play"))
        }
        b"Sound" => true,
        _ => false,
    }
}

struct Media<'c, 'a> {
    doc: &'a Document,
    /// Which standards ask a person to look.
    standards: &'static [&'static str],
    /// What has been visited. Shared media are judged once, and loops end.
    seen: FastSet<(Node, *const Dictionary)>,
    media: FastSet<*const Object>,
    collector: &'c mut IssueCollector,
}

pub fn check_media(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let doc = ctx.doc;
    let mut media = Media {
        doc,
        standards: if ctx.part == 1 {
            &["pdfua", "wcag"]
        } else {
            &["wcag"]
        },
        seen: FastSet::default(),
        media: FastSet::default(),
        collector,
    };
    if let Some(action) = ctx.catalog.get_opt(b"OpenAction") {
        let first = (Node::Action(true), action);
        media.follow(first, "/OpenAction", &Occurrence::document);
    }
    for (&page_number, &page_id) in &ctx.pages {
        let Some(page) = doc.get_object(page_id).ok().and_then(|o| get_dict(doc, o)) else {
            continue;
        };
        media.follow_events(page, &|| Occurrence::page(page_number));
        for item in ctx.page_annotations(page) {
            let Some(annot) = get_dict(doc, item) else {
                continue;
            };
            let bounds = get_dict_entry(doc, annot, b"Rect")
                .and_then(|r| get_rect_resolved(doc, r))
                .map(|r| Bounds::new(r[0], r[1], r[2], r[3]));
            let at = || Occurrence::at(Some(page_number), bounds);
            media.look_at_annotation(annot, &at);
            if let Some(action) = annot.get_opt(b"A") {
                media.follow((Node::Action(false), action), "/A", &at);
            }
            media.follow_events(annot, &at);
        }
    }
    let names = get_dict_entry(doc, ctx.catalog, b"Names")
        .and_then(|n| get_dict(doc, n))
        .and_then(|n| n.get_opt(b"Renditions"));
    if let Some(names) = names {
        let first = (Node::RenditionNames, names);
        media.follow(first, "", &Occurrence::document);
    }
}

impl<'a> Media<'_, 'a> {
    /// Asks a person to look at a film or a sound. `object` is what the file has of it.
    fn report(
        &mut self,
        object: &'a Object,
        medium: Medium,
        name: Option<&str>,
        at: &dyn Fn() -> Occurrence,
    ) {
        let object = resolve(self.doc, object).unwrap_or(object);
        if !self.media.insert(object) {
            return;
        }
        let (id, caption) = match medium {
            Medium::Film => ("media/film", FILM),
            Medium::Sound => (
                "media/sound",
                "Sound; a person has to check that what it says is there in another form, such as a transcript",
            ),
        };
        let place = match name.map(str::trim).filter(|name| !name.is_empty()) {
            Some(name) => at().about(quoted(name)),
            None => at(),
        };
        self.collector
            .add_issue(id, caption, "warning", self.standards, place);
    }

    fn report_start(&mut self, why: String, at: &dyn Fn() -> Occurrence) {
        self.collector.add_issue(
            "media/starts-by-itself",
            "Film or sound starts by itself; a person has to check that readers can stop it",
            "warning",
            &["wcag"],
            at().about(why),
        );
    }

    /// Follows the actions for events of a page or an annotation (ISO 32000-1, Tables 194 and 195).
    fn follow_events(&mut self, owner: &'a Dictionary, at: &dyn Fn() -> Occurrence) {
        let events = get_dict_entry(self.doc, owner, b"AA").and_then(|a| get_dict(self.doc, a));
        for (event, action) in events.into_iter().flat_map(Dictionary::iter) {
            // The page opens or closes, and the annotation can be seen or not.
            let is_alone = matches!(
                event.as_slice(),
                b"O" | b"C" | b"PO" | b"PC" | b"PV" | b"PI"
            );
            let name: String = String::from_utf8_lossy(event).chars().take(20).collect();
            let first = (Node::Action(is_alone), action);
            self.follow(first, &format!("/AA /{name}"), at);
        }
    }

    /// Looks for the media that an annotation has itself (ISO 32000-1, 12.5.6.16 and 12.5.6.17, and
    /// ISO 32000-2, 13.7).
    fn look_at_annotation(&mut self, annot: &'a Dictionary, at: &dyn Fn() -> Occurrence) {
        let doc = self.doc;
        let kind = get_dict_entry(doc, annot, b"Subtype").and_then(|s| s.as_name().ok());
        match kind {
            Some(b"Movie") => {
                if let Some(movie) = annot.get_opt(b"Movie") {
                    let file = get_dict(doc, movie).and_then(|movie| movie.get_opt(b"F"));
                    let name = file.and_then(|file| file_name(doc, file));
                    self.report(movie, Medium::Film, name.as_deref(), at);
                }
            }
            Some(b"Sound") => {
                if let Some(sound) = annot.get_opt(b"Sound") {
                    self.report(sound, Medium::Sound, None, at);
                }
            }
            Some(b"RichMedia") => {
                let entry = |key: &[u8]| {
                    get_dict_entry(doc, annot, key).and_then(|entry| get_dict(doc, entry))
                };
                let plays = entry(b"RichMediaContent")
                    .is_some_and(|content| self.look_at_configurations(content, at));
                let condition = entry(b"RichMediaSettings")
                    .and_then(|s| get_dict(doc, get_dict_entry(doc, s, b"Activation")?))
                    .and_then(|a| get_dict_entry(doc, a, b"Condition")?.as_name().ok());
                if let Some(condition @ (b"PO" | b"PV")) = condition.filter(|_| plays) {
                    let condition = String::from_utf8_lossy(condition);
                    let why = format!("/RichMediaSettings has the condition {condition}");
                    self.report_start(why, at);
                }
            }
            _ => {}
        }
    }

    /// Reports the films and sounds of a RichMedia annotation. Whether it has one: it can also
    /// have a model in three dimensions.
    fn look_at_configurations(
        &mut self,
        content: &'a Dictionary,
        at: &dyn Fn() -> Occurrence,
    ) -> bool {
        let doc = self.doc;
        let array = |dict: &'a Dictionary, key: &[u8]| {
            get_dict_entry(doc, dict, key).and_then(|a| get_array(doc, a))
        };
        let configurations = array(content, b"Configurations").into_iter().flatten();
        let mut plays = false;
        for object in configurations.take(CONFIGURATIONS) {
            let Some(configuration) = get_dict(doc, object) else {
                continue;
            };
            let instance = array(configuration, b"Instances")
                .and_then(|instances| get_dict(doc, instances.first()?));
            let kind = |dict: &'a Dictionary| {
                get_dict_entry(doc, dict, b"Subtype").and_then(|kind| kind.as_name().ok())
            };
            let kind = kind(configuration).or_else(|| kind(instance?));
            let name = instance.and_then(|instance| file_name(doc, instance.get_opt(b"Asset")?));
            let medium = match kind {
                Some(b"3D") => continue,
                Some(b"Sound") => Medium::Sound,
                Some(b"Video" | b"Flash") => Medium::Film,
                _ => medium_of("", name.as_deref().unwrap_or_default()),
            };
            plays = true;
            self.report(object, medium, name.as_deref(), at);
        }
        plays
    }

    /// Judges each media clip data dictionary that `first` leads to, and reports the media.
    /// `start` is what starts the action.
    fn follow(&mut self, first: (Node, &'a Object), start: &str, at: &dyn Fn() -> Occurrence) {
        let doc = self.doc;
        let mut stack = vec![first];
        while let Some((node, object)) = stack.pop() {
            let Some(dict) = get_dict(doc, object) else {
                // `/Next` holds one action or an array of them.
                if let (Node::Action(_), Some(actions)) = (node, get_array(doc, object)) {
                    stack.extend(
                        actions
                            .iter()
                            .filter(|action| get_dict(doc, action).is_some())
                            .map(|action| (node, action)),
                    );
                }
                continue;
            };
            if !self.seen.insert((node, dict)) {
                continue;
            }
            let kind = get_dict_entry(doc, dict, b"S").and_then(|s| s.as_name().ok());
            let array = |key: &[u8]| {
                get_dict_entry(doc, dict, key)
                    .and_then(|a| get_array(doc, a))
                    .into_iter()
                    .flatten()
            };
            match (node, kind) {
                (Node::Action(is_alone), _) => {
                    stack.extend(dict.get_opt(b"Next").map(|next| (node, next)));
                    let kind = kind.unwrap_or_default();
                    match kind {
                        b"Rendition" => {
                            stack.extend(dict.get_opt(b"R").map(|r| (Node::Rendition, r)));
                        }
                        b"Sound" => {
                            if let Some(sound) = dict.get_opt(b"Sound") {
                                self.report(sound, Medium::Sound, None, at);
                            }
                        }
                        _ => {}
                    }
                    if is_alone && plays(doc, dict, kind) {
                        let kind = String::from_utf8_lossy(kind);
                        self.report_start(format!("{start} is a {kind} action"), at);
                    }
                }
                (Node::Rendition, Some(b"SR")) => {
                    stack.extend(array(b"R").map(|r| (Node::Rendition, r)));
                }
                (Node::Rendition, _) => {
                    stack.extend(dict.get_opt(b"C").map(|c| (Node::Clip, c)));
                }
                // A media clip section plays part of another clip.
                (Node::Clip, Some(b"MCS")) => {
                    stack.extend(dict.get_opt(b"D").map(|d| (Node::Clip, d)));
                }
                (Node::Clip, _) => {
                    judge_clip(doc, dict, at, self.collector);
                    let data = dict.get_opt(b"D");
                    // A form XObject is a part of the page that does not move.
                    let is_file = |data: &&Object| {
                        !matches!(resolve(doc, data), None | Some(Object::Stream(_)))
                    };
                    if let Some(data) = data.filter(is_file) {
                        let name = file_name(doc, data);
                        let content_type = get_dict_entry(doc, dict, b"CT").and_then(get_str);
                        let medium = medium_of(
                            content_type.as_deref().unwrap_or_default(),
                            name.as_deref().unwrap_or_default(),
                        );
                        self.report(object, medium, name.as_deref(), at);
                    }
                }
                (Node::RenditionNames, _) => {
                    stack.extend(array(b"Kids").map(|kid| (Node::RenditionNames, kid)));
                    stack.extend(
                        array(b"Names")
                            .skip(1)
                            .step_by(2)
                            .map(|r| (Node::Rendition, r)),
                    );
                }
            }
        }
    }
}

fn judge_clip(
    doc: &Document,
    clip: &Dictionary,
    at: &dyn Fn() -> Occurrence,
    collector: &mut IssueCollector,
) {
    let has_text = |object: &Object| {
        resolve(doc, object)
            .and_then(get_str)
            .is_some_and(|text| !text.trim().is_empty())
    };
    // The standard asks for the entry, not for a particular value.
    if get_dict_entry(doc, clip, b"CT").is_some_and(|ct| !ct.is_null()) {
        collector.record_pass(UA);
    } else {
        collector.add_issue(
            "media-clip-type/missing",
            "Media clip has no content type (/CT)",
            "failed",
            UA,
            at(),
        );
    }
    // `/Alt` is a multi-language text array: pairs of a language and a text (ISO 32000-1,
    // 14.9.2.4 and Table 274).
    let alt = get_dict_entry(doc, clip, b"Alt").and_then(|a| get_array(doc, a));
    let (finding, caption) = match alt {
        None => ("missing", "Media clip has no alternate text (/Alt)"),
        Some(pairs) if pairs.iter().skip(1).step_by(2).any(has_text) => {
            return collector.record_pass(UA);
        }
        Some(_) => ("blank", "Media clip alternate text (/Alt) is blank"),
    };
    collector.add_issue(
        &format!("media-clip-alt/{finding}"),
        caption,
        "failed",
        UA,
        at(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_a_sound_by_its_type_or_its_name() {
        for (content_type, file) in [
            ("audio/mpeg", ""),
            ("Audio/MP4", "talk.mp4"),
            ("", "talk.MP3"),
            ("application/octet-stream", "a.b.wav"),
        ] {
            assert_eq!(medium_of(content_type, file), Medium::Sound, "{file}");
        }
        for (content_type, file) in [
            ("video/mp4", ""),
            ("video/ogg", "film.ogg"),
            ("", "film.mp4"),
            ("", "mp3"),
            ("", ""),
        ] {
            assert_eq!(medium_of(content_type, file), Medium::Film, "{file}");
        }
    }
}
