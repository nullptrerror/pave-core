// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Films, sounds, scripts that beep, and threads of articles.
use super::builder::{name, rect, text_string, Doc};
use lopdf::{dictionary, Dictionary, Object, ObjectId, Stream};

/// A page with a title, which says that it has media.
fn page() -> Doc {
    let mut d = Doc::new();
    let title = d.elem(None, "H1");
    d.text(title, 0, 72.0, 720.0, 18.0, "Films and sounds");
    d
}

/// Adds an annotation with a description, whose lower edge is at `y`.
fn annotation(d: &mut Doc, y: f32, subtype: &str, entries: Dictionary) {
    let owner = d.elem(None, "Annot");
    let mut annotation = dictionary! {
        "Subtype" => subtype, "Rect" => rect([72.0, y, 172.0, y + 30.0]),
        "Contents" => text_string("The harbour in the morning"),
    };
    annotation.extend(&entries);
    d.annot(0, annotation, Some(owner));
}

fn file(file: &str) -> Dictionary {
    dictionary! { "Type" => "Filespec", "F" => text_string(file), "UF" => text_string(file) }
}

/// An action that does `operation` (0 plays, 1 stops) with a clip.
fn rendition(d: &mut Doc, operation: i64, content_type: &str, clip: &str) -> Object {
    let clip = d.d.add_object(dictionary! {
        "Type" => "MediaClip", "S" => "MCD", "D" => file(clip), "CT" => text_string(content_type),
        "Alt" => vec![text_string("en-US"), text_string("The harbour in the morning")],
    });
    let rendition = dictionary! { "Type" => "Rendition", "S" => "MR", "C" => clip };
    let rendition = d.d.add_object(rendition);
    dictionary! { "S" => "Rendition", "OP" => operation, "R" => rendition }.into()
}

fn sound(d: &mut Doc) -> ObjectId {
    let entries = dictionary! { "Type" => "Sound", "R" => 8000, "C" => 1, "B" => 8 };
    d.d.add_object(Stream::new(entries, vec![128; 80]))
}

/// A RichMedia annotation, which says of its content what it is and when it starts.
fn rich_media(d: &mut Doc, y: f32, kind: &str, asset: &str, condition: &str) {
    let asset = d.d.add_object(file(asset));
    let instance = dictionary! { "Subtype" => kind, "Asset" => asset };
    let configuration = dictionary! { "Subtype" => kind, "Instances" => vec![instance.into()] };
    let content = dictionary! { "Configurations" => vec![configuration.into()] };
    let activation = dictionary! { "Condition" => condition };
    let settings = dictionary! { "Activation" => activation };
    let entries = dictionary! { "RichMediaContent" => content, "RichMediaSettings" => settings };
    annotation(d, y, "RichMedia", entries);
}

/// Films and sounds in each way that PDF has for them, which all wait for the reader, and a model
/// in three dimensions, which is none.
pub fn films_and_sounds() -> Vec<u8> {
    let mut d = page();
    let film = rendition(&mut d, 0, "video/mp4", "harbour.mp4");
    annotation(&mut d, 660.0, "Screen", dictionary! { "A" => film.clone() });
    // The same action again.
    annotation(&mut d, 620.0, "Screen", dictionary! { "A" => film });
    let audio = rendition(&mut d, 0, "audio/mpeg", "gulls.mp3");
    annotation(&mut d, 580.0, "Screen", dictionary! { "A" => audio });
    // The name says what the type does not.
    let audio = rendition(&mut d, 0, "", "Waves.WAV");
    annotation(&mut d, 540.0, "Screen", dictionary! { "A" => audio });
    let movie = dictionary! { "F" => file("ferry.mov") };
    annotation(&mut d, 500.0, "Movie", dictionary! { "Movie" => movie });
    let horn = sound(&mut d);
    annotation(&mut d, 460.0, "Sound", dictionary! { "Sound" => horn });
    rich_media(&mut d, 420.0, "Video", "ships.mp4", "XA");
    rich_media(&mut d, 380.0, "Sound", "wind.mp3", "XA");
    rich_media(&mut d, 340.0, "3D", "crane.u3d", "PO");
    let horn = dictionary! { "S" => "Sound", "Sound" => horn };
    annotation(&mut d, 300.0, "Screen", dictionary! { "A" => horn });
    d.finish()
}

/// Media that start when a page opens or can be seen. A film that stops then is not one of them.
pub fn starting() -> Vec<u8> {
    let mut d = page();
    let play = rendition(&mut d, 0, "video/mp4", "harbour.mp4");
    let stop = rendition(&mut d, 1, "video/mp4", "harbour.mp4");
    let events = dictionary! { "PO" => play.clone(), "PC" => stop.clone() };
    annotation(&mut d, 660.0, "Screen", dictionary! { "AA" => events });
    let events = dictionary! { "PV" => stop, "U" => play };
    annotation(&mut d, 620.0, "Screen", dictionary! { "AA" => events });
    rich_media(&mut d, 580.0, "Video", "ships.mp4", "PV");
    let horn = sound(&mut d);
    let horn = dictionary! { "S" => "Sound", "Sound" => horn };
    let page = d.pages[0];
    d.patches.push(Box::new(move |doc| {
        let events = dictionary! { "O" => horn };
        doc.get_dictionary_mut(page).unwrap().set("AA", events);
    }));
    let next = dictionary! { "S" => "Movie", "T" => text_string("Ferry") };
    let first =
        dictionary! { "S" => "GoTo", "D" => vec![page.into(), name("Fit")], "Next" => next };
    d.catalog_extra.set("OpenAction", first);
    d.finish()
}

/// Two columns whose paragraphs are tagged from left to right, with threads of articles.
fn threads(threads: &[(&str, &[usize])]) -> Vec<u8> {
    const COLUMN: [f32; 3] = [72.0, 230.0, 388.0];
    let mut d = page();
    let texts = [
        ["The harbour opens at six ", "on every day of the week."],
        ["Ferries leave at seven ", "and go back in the evening."],
        ["The market is at noon ", "in front of the town hall."],
    ];
    for (x, lines) in COLUMN.into_iter().zip(texts) {
        let column = d.elem(None, "P");
        for (y, line) in [660.0, 644.0].into_iter().zip(lines) {
            d.text(column, 0, x, y, 10.0, line);
        }
    }
    let page = d.pages[0];
    let threads: Vec<Object> = threads
        .iter()
        .map(|(title, columns)| {
            let beads: Vec<ObjectId> = columns.iter().map(|_| d.d.new_object_id()).collect();
            let thread = d.d.new_object_id();
            for (i, &column) in columns.iter().enumerate() {
                let x = COLUMN[column];
                let bead = dictionary! {
                    "Type" => "Bead", "T" => thread, "P" => page,
                    "R" => rect([x - 4.0, 600.0, x + 140.0, 676.0]),
                    "N" => beads[(i + 1) % beads.len()],
                    "V" => beads[(i + beads.len() - 1) % beads.len()],
                };
                d.d.objects.insert(beads[i], bead.into());
            }
            let about = dictionary! { "Title" => text_string(title) };
            let first = dictionary! { "Type" => "Thread", "F" => beads[0], "I" => about };
            d.d.objects.insert(thread, first.into());
            thread.into()
        })
        .collect();
    d.catalog_extra.set("Threads", threads);
    d.finish()
}

/// One thread goes back to a column that the tags have before.
pub fn threads_in_another_order() -> Vec<u8> {
    threads(&[("Times", &[0, 1]), ("News", &[0, 2, 1])])
}

/// Threads that leave something out, but follow the tags.
pub fn threads_in_order() -> Vec<u8> {
    threads(&[("All", &[0, 1, 2]), ("Market", &[0, 2]), ("One", &[1])])
}
