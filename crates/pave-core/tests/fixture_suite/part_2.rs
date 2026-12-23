// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Files that say they are PDF/UA-2 (ISO 14289-2). Each function builds one of them, or a few that
//! differ in one point.
use super::builder::{name, rect, text_string, xmp, Doc};
use super::cases::{basic, math_formula};
use lopdf::{dictionary, Dictionary, Object, ObjectId, Stream};

pub const PDF_2: &str = "http://iso.org/pdf2/ssn";

/// The clean document as a PDF/UA-2 file, and the PDF 2.0 namespace in it.
pub fn basic_2() -> (Doc, ObjectId) {
    let mut d = basic();
    d.d.version = "2.0".to_string();
    d.meta.xmp_raw = Some(Some(identified("<pdfuaid:rev>2024</pdfuaid:rev>")));
    let space = d.namespace(PDF_2, &[]);
    let document = d.document_elem;
    d.set(document, "NS", space);
    let heading = first_kid(&d);
    outline(
        &mut d,
        "ADA fixture",
        dictionary! { "SD" => vec![heading.into(), name("Fit")] },
    );
    (d, space)
}

/// Metadata of a PDF/UA-2 file with `revision` after the number of the part.
fn identified(revision: &str) -> String {
    let part = "</pdfuaid:part>";
    xmp(Some("ADA fixture"), Some(2)).replace(part, &format!("{part}{revision}"))
}

fn first_kid(d: &Doc) -> ObjectId {
    d.kids[&d.document_elem][0].as_reference().unwrap()
}

/// Replaces the bookmarks by one whose action goes to `target`, the rest of a `GoTo` action.
fn outline(d: &mut Doc, title: &str, target: Dictionary) {
    d.meta.outline = None;
    let mut action = target;
    action.set("S", "GoTo");
    let outlines = d.d.new_object_id();
    let item = d.d.add_object(
        dictionary! { "Title" => text_string(title), "Parent" => outlines, "A" => action },
    );
    let dictionary =
        dictionary! { "Type" => "Outlines", "First" => item, "Last" => item, "Count" => 1 };
    d.d.objects.insert(outlines, dictionary.into());
    d.catalog_extra.set("Outlines", outlines);
}

/// An element of the type `tag` in the namespace `space`.
fn typed(d: &mut Doc, parent: Option<ObjectId>, tag: &str, space: ObjectId) -> ObjectId {
    let e = d.elem(parent, tag);
    d.set(e, "NS", space);
    e
}

/// Puts the entries of `more` in `entries`, in place of those of the same names.
fn set_all(entries: &mut Dictionary, more: Dictionary) {
    for (key, value) in more.iter() {
        entries.set(key.clone(), value.clone());
    }
}

/// The place `y` on the first page, with no structure element.
fn page_target(d: &Doc, y: i64) -> Object {
    vec![
        d.pages[0].into(),
        "XYZ".into(),
        72.into(),
        y.into(),
        0.into(),
    ]
    .into()
}

/// A table with a header row and rows of as many cells as `rows` says.
fn table(d: &mut Doc, y: f32, rows: &[usize]) {
    let t = d.elem(None, "Table");
    for (r, &cells) in rows.iter().enumerate() {
        let row = d.elem(Some(t), "TR");
        for c in 0..cells {
            let cell = d.elem(Some(row), if r == 0 { "TH" } else { "TD" });
            let (x, y) = (72.0 + 120.0 * c as f32, y - 15.0 * r as f32);
            d.text(cell, 0, x, y, 12.0, "Cell");
        }
    }
}

/// A list with the labels 1 and 2.
fn numbered_list(d: &mut Doc, y: f32) -> ObjectId {
    let list = d.elem(None, "L");
    for (i, label) in ["1.", "2."].iter().enumerate() {
        let item = d.elem(Some(list), "LI");
        let y = y - 15.0 * i as f32;
        for (tag, x, text) in [("Lbl", 72.0, *label), ("LBody", 100.0, "Item")] {
            let part = d.elem(Some(item), tag);
            d.text(part, 0, x, y, 12.0, text);
        }
    }
    list
}

/// A link in a paragraph with the text `label` and the annotation entries in `more`.
fn link(d: &mut Doc, y: f32, label: &str, more: Dictionary) -> ObjectId {
    let p = d.elem(None, "P");
    let l = d.elem(Some(p), "Link");
    d.text(l, 0, 72.0, y, 12.0, label);
    link_annotation(d, l, y, label, more);
    l
}

fn link_annotation(d: &mut Doc, owner: ObjectId, y: f32, label: &str, more: Dictionary) {
    let mut a = dictionary! { "Subtype" => "Link", "Rect" => rect([72.0, y - 2.0, 200.0, y + 12.0]),
    "Border" => vec![0.into(), 0.into(), 0.into()], "Contents" => text_string(label) };
    set_all(&mut a, more);
    d.annot(0, a, Some(owner));
}

fn uri(address: &str) -> Dictionary {
    dictionary! { "A" => dictionary! { "S" => "URI", "URI" => text_string(address) } }
}

/// A text field in `form` with the entries in `more`.
fn field(d: &mut Doc, form: Option<ObjectId>, title: &str, at: [f32; 4], more: Dictionary) {
    let mut w = dictionary! { "Subtype" => "Widget", "FT" => "Tx", "T" => text_string(title), "Rect" => rect(at),
    "TU" => text_string(title), "F" => 4, "DA" => text_string("/F1 12 Tf 0 g") };
    set_all(&mut w, more);
    let id = d.annot(0, w, form);
    d.fields.push(id.into());
}

/// A mark-up annotation of the type `subtype` in an `Annot` element, with the entries in `more`.
fn markup(d: &mut Doc, subtype: &str, y: f32, more: Dictionary) -> ObjectId {
    let owner = d.elem(None, "Annot");
    let mut a = dictionary! { "Subtype" => subtype, "Rect" => rect([400.0, y, 420.0, y + 20.0]), "F" => 4,
    "Contents" => text_string("Comment") };
    set_all(&mut a, more);
    d.annot(0, a, Some(owner));
    owner
}

fn file(d: &mut Doc, more: Dictionary) -> ObjectId {
    let stream = Stream::new(
        dictionary! { "Type" => "EmbeddedFile", "Subtype" => "text/plain" },
        b"hello".to_vec(),
    );
    let data = d.d.add_object(stream);
    let mut file = dictionary! { "Type" => "Filespec", "F" => text_string("hello.txt"), "UF" => text_string("hello.txt"),
    "EF" => dictionary! { "F" => data, "UF" => data } };
    set_all(&mut file, more);
    d.d.add_object(file)
}

fn embed(d: &mut Doc, file: ObjectId) {
    let files = dictionary! { "Names" => vec![text_string("hello.txt"), file.into()] };
    d.catalog_extra
        .set("Names", dictionary! { "EmbeddedFiles" => files });
}

/// What PDF/UA-2 asks for, done right.
pub fn conforming() -> Vec<u8> {
    let (mut d, space) = basic_2();
    let heading = first_kid(&d);

    let toc = d.elem(None, "TOC");
    let entry = d.elem(Some(toc), "TOCI");
    d.set(entry, "Ref", vec![heading.into()]);
    let reference = d.elem(Some(entry), "Reference");
    d.text(reference, 0, 72.0, 640.0, 12.0, "ADA fixture 1");
    let target = dictionary! { "S" => "GoTo", "SD" => vec![heading.into(), name("Fit")] };
    link_annotation(
        &mut d,
        reference,
        640.0,
        "ADA fixture",
        dictionary! { "A" => target },
    );

    let p = d.elem(None, "P");
    let mark = typed(&mut d, Some(p), "Lbl", space);
    let note = typed(&mut d, Some(p), "FENote", space);
    d.text(p, 0, 72.0, 620.0, 12.0, "Text with a note");
    d.text(mark, 0, 190.0, 620.0, 12.0, "1");
    let label = typed(&mut d, Some(note), "Lbl", space);
    d.text(label, 0, 72.0, 60.0, 12.0, "1");
    d.text(note, 0, 84.0, 60.0, 12.0, "The note.");
    d.set(note, "Ref", vec![mark.into()]);
    d.set(
        note,
        "A",
        dictionary! { "O" => "FENote", "NoteType" => "Footnote" },
    );

    // The place of the header cells says what they are for.
    table(&mut d, 600.0, &[2, 2]);
    math_formula(&mut d);
    let list = numbered_list(&mut d, 520.0);
    d.set(
        list,
        "A",
        dictionary! { "O" => "List", "ListNumbering" => "Decimal" },
    );

    let form = d.elem(None, "Form");
    let label = d.elem(Some(form), "Lbl");
    d.text(label, 0, 72.0, 480.0, 12.0, "Name");
    field(
        &mut d,
        Some(form),
        "Name",
        [120.0, 476.0, 300.0, 494.0],
        dictionary! {},
    );

    let rich = "<body xmlns=\"http://www.w3.org/1999/xhtml\"><p>A <b>bold</b> comment</p></body>";
    let text =
        dictionary! { "Contents" => text_string("A bold comment"), "RC" => text_string(rich) };
    markup(&mut d, "Text", 480.0, text);
    let attached = file(
        &mut d,
        dictionary! { "Desc" => text_string("A greeting"), "AFRelationship" => "Supplement" },
    );
    embed(&mut d, attached);
    markup(
        &mut d,
        "FileAttachment",
        440.0,
        dictionary! { "FS" => attached },
    );
    d.finish()
}

/// Metadata without the edition.
pub fn without_edition(revision: &str) -> Vec<u8> {
    let (mut d, _) = basic_2();
    d.meta.xmp_raw = Some(Some(identified(revision)));
    d.finish()
}

/// A PDF 1.7 file whose `Document` element is of no namespace.
pub fn old_version() -> Vec<u8> {
    let (mut d, _) = basic_2();
    d.d.version = "1.7".to_string();
    let document = d.document_elem;
    d.elems.get_mut(&document).unwrap().remove(b"NS");
    d.finish()
}

/// A paragraph next to the `Document` element.
pub fn two_top_elements() -> Vec<u8> {
    let (mut d, _) = basic_2();
    let p = d.root_elem("P");
    d.text(p, 0, 72.0, 620.0, 12.0, "At the top");
    d.finish()
}

/// Types that PDF/UA-2 does not take, or not like this.
pub fn types() -> Vec<u8> {
    let (mut d, space) = basic_2();
    let h = d.elem(None, "H");
    d.text(h, 0, 72.0, 640.0, 14.0, "Heading");

    let note = d.elem(None, "Note");
    d.set(note, "ID", text_string("note-1"));
    d.text(note, 0, 72.0, 620.0, 12.0, "1 Old note.");
    let p = d.elem(None, "P");
    let mark = typed(&mut d, Some(p), "Lbl", space);
    d.text(mark, 0, 72.0, 600.0, 12.0, "2");
    let side = typed(&mut d, Some(p), "FENote", space);
    d.text(side, 0, 72.0, 60.0, 12.0, "2 A note.");
    d.set(side, "Ref", vec![mark.into()]);
    d.set(
        side,
        "A",
        dictionary! { "O" => "FENote", "NoteType" => "Sidenote" },
    );

    let toc = d.elem(None, "TOC");
    let entry = d.elem(Some(toc), "TOCI");
    d.text(entry, 0, 72.0, 580.0, 12.0, "Heading 1");

    let mathml = d.namespace("http://www.w3.org/1998/Math/MathML", &[]);
    let p = d.elem(None, "P");
    let math = typed(&mut d, Some(p), "math", mathml);
    let number = typed(&mut d, Some(math), "mn", mathml);
    d.text(number, 0, 72.0, 560.0, 12.0, "1");

    // A namespace whose type is mapped to another type of it.
    let own = d.d.new_object_id();
    let mappings = dictionary! { "remark" => vec![name("text"), own.into()], "text" => vec![name("P"), space.into()] };
    let namespace = dictionary! { "Type" => "Namespace", "NS" => text_string("https://example.com/ns"), "RoleMapNS" => mappings };
    d.d.objects.insert(own, namespace.into());
    d.namespaces.push(own.into());
    let remark = typed(&mut d, None, "remark", own);
    d.text(remark, 0, 72.0, 540.0, 12.0, "A remark.");
    d.finish()
}

/// A title of PDF 2.0 that holds paragraphs.
pub fn title() -> Vec<u8> {
    let (mut d, space) = basic_2();
    let title = typed(&mut d, None, "Title", space);
    for (y, text) in [(620.0, "First line"), (600.0, "Second line")] {
        let p = typed(&mut d, Some(title), "P", space);
        d.text(p, 0, 72.0, y, 12.0, text);
    }
    d.finish()
}

/// A table with a short row, and a list with labels of a kind that it does not state.
pub fn table_and_list() -> Vec<u8> {
    let (mut d, _) = basic_2();
    table(&mut d, 620.0, &[3, 3, 2, 3]);
    numbered_list(&mut d, 540.0);
    d.finish()
}

/// What only PDF/UA-1 asks for: headings without gaps, annotations in the structure tree, and
/// `/Tabs /S`.
pub fn only_part_1() -> Vec<u8> {
    let (mut d, _) = basic_2();
    let h = d.elem(None, "H3");
    d.text(h, 0, 72.0, 620.0, 14.0, "Heading");
    let comment = dictionary! { "Subtype" => "Text", "Rect" => rect([400.0, 600.0, 420.0, 620.0]), "F" => 4,
    "Contents" => text_string("Comment") };
    d.annot(0, comment, None);
    d.patches.push(Box::new(|doc| set_tabs(doc, Some("W"))));
    d.finish()
}

fn set_tabs(doc: &mut lopdf::Document, tabs: Option<&str>) {
    let page = doc.get_pages()[&1];
    let page = doc.get_dictionary_mut(page).unwrap();
    match tabs {
        Some(tabs) => page.set("Tabs", name(tabs)),
        None => drop(page.remove(b"Tabs")),
    }
}

/// Links, bookmarks and an opening action that lead to a place on a page, and links to different
/// targets in one element.
pub fn destinations() -> Vec<u8> {
    let (mut d, _) = basic_2();
    let place = page_target(&d, 700);
    d.catalog_extra.set("OpenAction", place.clone());
    outline(
        &mut d,
        "ADA fixture",
        dictionary! { "D" => text_string("top") },
    );
    let names = dictionary! { "Names" => vec![text_string("top"), dictionary! { "D" => place.clone() }.into()] };
    d.catalog_extra
        .set("Names", dictionary! { "Dests" => names });
    link(&mut d, 620.0, "To the top", dictionary! { "Dest" => place });
    let twice = link(&mut d, 600.0, "Two pages", uri("https://example.com/1"));
    link_annotation(
        &mut d,
        twice,
        600.0,
        "Two pages",
        uri("https://example.com/2"),
    );
    // The parts of one link on two lines.
    let same = link(&mut d, 580.0, "One page", uri("https://example.com/1"));
    link_annotation(
        &mut d,
        same,
        560.0,
        "One page",
        uri("https://example.com/1"),
    );
    d.finish()
}

/// Annotations that are tagged, described or allowed in another way than PDF/UA-2 asks for.
pub fn annotations() -> Vec<u8> {
    let (mut d, _) = basic_2();
    let hidden = 4 | 1 << 5;
    markup(&mut d, "Highlight", 620.0, dictionary! { "F" => hidden });
    let two = markup(&mut d, "Square", 580.0, dictionary! {});
    d.set(two, "Alt", text_string("Another description"));
    markup(&mut d, "Popup", 540.0, dictionary! {});
    let sound = Stream::new(dictionary! { "Type" => "Sound", "R" => 8000 }, vec![0; 8]);
    let sound = d.d.add_object(sound);
    markup(&mut d, "Sound", 500.0, dictionary! { "Sound" => sound });
    let rich = "<body xmlns=\"http://www.w3.org/1999/xhtml\"><p>Another comment</p></body>";
    markup(
        &mut d,
        "Text",
        460.0,
        dictionary! { "RC" => text_string(rich) },
    );
    d.patches.push(Box::new(|doc| set_tabs(doc, None)));
    d.finish()
}

/// Annotations without a text: a stamp whose icon has a name, one without, and a highlight, for
/// which PDF/UA-2 asks for none.
pub fn annotation_texts() -> Vec<u8> {
    let (mut d, _) = basic_2();
    let none = || dictionary! { "Contents" => Object::Null };
    let mut named = none();
    named.set("Name", name("Approved"));
    markup(&mut d, "Stamp", 620.0, named);
    markup(&mut d, "Stamp", 580.0, none());
    markup(&mut d, "Highlight", 540.0, none());
    d.finish()
}

/// CID fonts for the supplements 2 and 6 of a character collection with a CMap for supplement 4.
pub fn supplements() -> Vec<u8> {
    let (mut d, _) = basic_2();
    for (resource, supplement, y) in [("C1", 2, 620.0), ("C2", 6, 590.0)] {
        let font = d.type0_font(Some(name("Identity")));
        let font_entries = d.d.get_dictionary_mut(font).unwrap();
        font_entries.set("Encoding", name("UniJIS-UCS2-H"));
        let cid_font = font_entries.get(b"DescendantFonts").unwrap();
        let cid_font = cid_font.as_array().unwrap()[0].as_reference().unwrap();
        let collection = dictionary! { "Registry" => text_string("Adobe"), "Ordering" => text_string("Japan1"), "Supplement" => supplement };
        let cid_font = d.d.get_dictionary_mut(cid_font).unwrap();
        cid_font.set("CIDSystemInfo", collection);
        d.add_font(0, resource, font);
        let p = d.elem(None, "P");
        d.text_in(p, 0, resource, 72.0, y, 12.0, "<0041>");
    }
    d.finish()
}

/// Files without a description or without what they are for, and an XFA form.
pub fn files() -> Vec<u8> {
    let (mut d, _) = basic_2();
    let attached = file(&mut d, dictionary! {});
    embed(&mut d, attached);
    markup(
        &mut d,
        "FileAttachment",
        600.0,
        dictionary! { "FS" => attached },
    );
    let xfa =
        d.d.add_object(Stream::new(dictionary! {}, b"<xdp/>".to_vec()));
    let form = dictionary! { "Fields" => Vec::<Object>::new(), "XFA" => xfa };
    d.catalog_extra.set("AcroForm", form);
    d.finish()
}

/// Form fields without a label, with actions, without a size, and two in one element.
pub fn fields() -> Vec<u8> {
    let (mut d, _) = basic_2();
    let bare = d.elem(None, "Form");
    field(
        &mut d,
        Some(bare),
        "bare",
        [72.0, 600.0, 272.0, 620.0],
        dictionary! {},
    );

    let mut labelled = |y: f32| {
        let form = d.elem(None, "Form");
        let label = d.elem(Some(form), "Lbl");
        d.text(label, 0, 72.0, y, 12.0, "Label");
        form
    };
    let (active, empty, double) = (labelled(570.0), labelled(540.0), labelled(510.0));
    let script = dictionary! { "S" => "JavaScript", "JS" => text_string("1") };
    let actions = dictionary! { "AA" => dictionary! { "K" => script } };
    field(
        &mut d,
        Some(active),
        "active",
        [120.0, 566.0, 272.0, 584.0],
        actions,
    );
    field(
        &mut d,
        Some(empty),
        "empty",
        [120.0, 540.0, 120.0, 540.0],
        dictionary! {},
    );
    for (title, x) in [("left", 120.0), ("right", 220.0)] {
        let at = [x, 506.0, x + 80.0, 524.0];
        field(&mut d, Some(double), title, at, dictionary! {});
    }
    d.finish()
}

/// Characters of a private use area in the texts for assistive technology.
pub fn private_use() -> Vec<u8> {
    let (mut d, _) = basic_2();
    let heading = first_kid(&d);
    let target = dictionary! { "SD" => vec![heading.into(), name("Fit")] };
    outline(&mut d, "\u{feff}ADA \u{E001}", target);
    d.figure(None, 0, 72.0, 500.0, Some("\u{feff}A square \u{F0B7}"));
    markup(
        &mut d,
        "Square",
        600.0,
        dictionary! { "Contents" => text_string("\u{feff}\u{E002}") },
    );
    d.finish()
}
