// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Synthetic tagged PDF/UA-1 fixture document builder.
//!
//! Every fixture starts from `Doc::new()`, a minimal conforming tagged PDF/UA-1
//! document using the self-made `PaveBox` TrueType font, and introduces one targeted
//! structural, metadata, font, annotation, or content-stream variation.

use super::font;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use std::collections::BTreeMap;

pub fn text_string(s: &str) -> Object {
    Object::String(s.as_bytes().to_vec(), StringFormat::Literal)
}
pub fn name(s: &str) -> Object {
    Object::Name(s.as_bytes().to_vec())
}
pub fn rect(r: [f32; 4]) -> Object {
    Object::Array(r.iter().map(|&v| Object::Real(v as f64)).collect())
}

/// A PDF string in a content stream: `(...)` with `(`, `)` and `\` escaped.
pub fn pdf_str(s: &str) -> String {
    let mut out = String::from("(");
    for c in s.chars() {
        if matches!(c, '(' | ')' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push(')');
    out
}

/// What the catalog and document-level metadata say; `Doc::new()` sets everything PDF/UA needs.
pub struct Meta {
    pub title: Option<String>,
    pub xmp_title: Option<String>,
    pub lang: Option<String>,
    pub display_doc_title: Option<bool>,
    pub pdfua_part: Option<i64>,
    pub marked: Option<bool>,
    pub tabs_s: bool,
    /// A bookmark to the first page with this title (the quality profile expects an outline
    /// when headings are present).
    pub outline: Option<String>,
    /// The XMP metadata stream: None writes the standard one (title, PDF/UA identifier);
    /// Some(None) leaves it out; Some(Some(xml)) writes `xml` instead.
    pub xmp_raw: Option<Option<String>>,
}

/// Post-assembly document mutation hook run immediately before saving.
pub type DocPatch = Box<dyn FnOnce(&mut Document)>;

/// A tagged document under construction. Structure elements are held as dictionaries until
/// `finish`, so their kids can be added in any order.
pub struct Doc {
    pub d: Document,
    pub pages_id: ObjectId,
    pub pages: Vec<ObjectId>,
    pub contents: Vec<Vec<u8>>,
    pub resources: Vec<Dictionary>,
    pub annots: Vec<Vec<Object>>,
    pub font: ObjectId,
    pub root: ObjectId,
    pub document_elem: ObjectId,
    pub elems: BTreeMap<ObjectId, Dictionary>,
    pub kids: BTreeMap<ObjectId, Vec<Object>>,
    /// Per page, the element owning each MCID (the parent tree's arrays).
    pub mcids: Vec<Vec<Object>>,
    /// Parent tree entries of annotations and XObjects (key, element).
    pub parents: Vec<(i64, ObjectId)>,
    pub next_parent: i64,
    pub meta: Meta,
    pub tagged: bool,
    pub catalog_extra: Dictionary,
    pub role_map: Dictionary,
    /// The namespaces of the StructTreeRoot.
    pub namespaces: Vec<Object>,
    pub class_map: Dictionary,
    /// Entries added to the Info dictionary (written when there is a title or any entry).
    pub info_extra: Dictionary,
    /// Kids of the StructTreeRoot after the Document element.
    pub root_kids: Vec<Object>,
    /// Form fields (the AcroForm's /Fields).
    pub fields: Vec<Object>,
    /// Changes to the finished objects, made just before saving (parent tree defects and the like).
    pub patches: Vec<DocPatch>,
    /// Encrypts the file (RC4 128-bit, revision 3, empty user password) with these permissions.
    pub encrypt: Option<lopdf::Permissions>,
    /// Byte replacements in the saved file, each of bytes found exactly once by as many
    /// (the offsets stay right): syntax lopdf will not write, such as a malformed name.
    pub byte_patches: Vec<(&'static [u8], &'static [u8])>,
}

impl Doc {
    /// One empty US Letter page, the embedded box font as /F1, a StructTreeRoot holding a
    /// Document element, Lang en-US, a title in Info and XMP, DisplayDocTitle, PDF/UA-1 identifier.
    pub fn new() -> Doc {
        let mut d = Document::with_version("1.7");
        let pages_id = d.new_object_id();
        let program = font::truetype();
        let file = d.add_object(Stream::new(
            dictionary! { "Length1" => program.len() as i64 },
            program,
        ));
        let descriptor = d.add_object(dictionary! {
            "Type" => "FontDescriptor", "FontName" => "PaveBox", "Flags" => 32,
            "FontBBox" => vec![0.into(), (-180).into(), (font::ADVANCE as i64).into(), (font::CAP_HEIGHT as i64).into()],
            "ItalicAngle" => 0, "Ascent" => font::ASCENT as i64, "Descent" => font::DESCENT as i64,
            "CapHeight" => font::CAP_HEIGHT as i64, "StemV" => 80, "FontFile2" => file,
        });
        let widths: Vec<Object> = (32..=126)
            .map(|_| Object::Integer(font::ADVANCE as i64))
            .collect();
        let font = d.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "PaveBox", "FirstChar" => 32, "LastChar" => 126,
            "Widths" => widths, "Encoding" => "WinAnsiEncoding", "FontDescriptor" => descriptor,
        });
        let root = d.new_object_id();
        let document_elem = d.new_object_id();
        let mut doc = Doc {
            d,
            pages_id,
            pages: vec![],
            contents: vec![],
            resources: vec![],
            annots: vec![],
            font,
            root,
            document_elem,
            elems: BTreeMap::new(),
            kids: BTreeMap::new(),
            mcids: vec![],
            parents: vec![],
            next_parent: 0,
            meta: Meta {
                title: Some("ADA fixture".into()),
                xmp_title: Some("ADA fixture".into()),
                lang: Some("en-US".into()),
                display_doc_title: Some(true),
                pdfua_part: Some(1),
                marked: Some(true),
                tabs_s: true,
                outline: Some("ADA fixture".into()),
                xmp_raw: None,
            },
            tagged: true,
            catalog_extra: Dictionary::new(),
            role_map: Dictionary::new(),
            namespaces: vec![],
            class_map: Dictionary::new(),
            info_extra: Dictionary::new(),
            root_kids: vec![],
            fields: vec![],
            patches: vec![],
            encrypt: None,
            byte_patches: vec![],
        };
        doc.elems.insert(
            document_elem,
            dictionary! { "Type" => "StructElem", "S" => "Document", "P" => root },
        );
        doc.add_page();
        doc
    }

    /// Adds a US Letter page; returns its index.
    pub fn add_page(&mut self) -> usize {
        let id = self.d.new_object_id();
        self.pages.push(id);
        self.contents.push(Vec::new());
        self.resources
            .push(dictionary! { "Font" => dictionary! { "F1" => self.font } });
        self.annots.push(vec![]);
        self.mcids.push(vec![]);
        self.pages.len() - 1
    }

    pub fn draw(&mut self, page: usize, ops: &str) {
        self.contents[page].extend_from_slice(ops.as_bytes());
        self.contents[page].push(b'\n');
    }
    pub fn draw_bytes(&mut self, page: usize, ops: &[u8]) {
        self.contents[page].extend_from_slice(ops);
        self.contents[page].push(b'\n');
    }

    /// A structure element of type `tag` under `parent` (the Document element when None).
    pub fn elem(&mut self, parent: Option<ObjectId>, tag: &str) -> ObjectId {
        let parent = parent.unwrap_or(self.document_elem);
        let id = self.d.new_object_id();
        self.elems.insert(
            id,
            dictionary! { "Type" => "StructElem", "S" => name(tag), "P" => parent },
        );
        self.kids.entry(parent).or_default().push(id.into());
        id
    }

    /// A structure element directly under the StructTreeRoot (beside the Document element).
    pub fn root_elem(&mut self, tag: &str) -> ObjectId {
        let id = self.d.new_object_id();
        self.elems.insert(
            id,
            dictionary! { "Type" => "StructElem", "S" => name(tag), "P" => self.root },
        );
        self.root_kids.push(id.into());
        id
    }

    /// Adds a namespace with mappings, each to a type and its namespace.
    pub fn namespace(&mut self, uri: &str, mappings: &[(&str, &str, ObjectId)]) -> ObjectId {
        let mut namespace = dictionary! { "Type" => "Namespace", "NS" => text_string(uri) };
        if !mappings.is_empty() {
            let mut entries = Dictionary::new();
            for &(from, to, space) in mappings {
                entries.set(from, vec![name(to), space.into()]);
            }
            namespace.set("RoleMapNS", entries);
        }
        let id = self.d.add_object(namespace);
        self.namespaces.push(id.into());
        id
    }

    /// Adds font `font` to the page's resources as `/<res>`.
    pub fn add_font(&mut self, page: usize, res: &str, font: ObjectId) {
        self.resources[page]
            .get_mut(b"Font")
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set(res, font);
    }

    /// Text in `elem` in font resource `res` (no other change from `text`).
    #[allow(clippy::too_many_arguments)]
    pub fn text_in(
        &mut self,
        elem: ObjectId,
        page: usize,
        res: &str,
        x: f32,
        y: f32,
        size: f32,
        shown: &str,
    ) {
        let tag = self.content_tag(elem);
        let mcid = self.mcid(elem, page);
        self.draw(
            page,
            &format!(
                "/{tag} <</MCID {mcid}>> BDC BT /{res} {size} Tf {x} {y} Td {shown} Tj ET EMC"
            ),
        );
    }

    /// A Type 3 font of boxes for codes 65-67 named by `glyph_names` (with a ToUnicode CMap
    /// when `to_unicode`).
    pub fn type3_font(&mut self, glyph_names: [&str; 3], to_unicode: bool) -> ObjectId {
        let mut procs = Dictionary::new();
        for g in glyph_names {
            let proc_ = self.d.add_object(Stream::new(
                Dictionary::new(),
                b"600 0 60 0 540 700 d1 60 0 480 700 re f".to_vec(),
            ));
            procs.set(g, proc_);
        }
        let differences: Vec<Object> = std::iter::once(Object::Integer(65))
            .chain(glyph_names.iter().map(|g| name(g)))
            .collect();
        let mut f = dictionary! {
            "Type" => "Font", "Subtype" => "Type3", "FontBBox" => vec![0.into(), 0.into(), 600.into(), 700.into()],
            "FontMatrix" => vec![0.001.into(), 0.into(), 0.into(), 0.001.into(), 0.into(), 0.into()],
            "CharProcs" => procs, "Encoding" => dictionary! { "Type" => "Encoding", "Differences" => differences },
            "FirstChar" => 65, "LastChar" => 67, "Widths" => vec![600.into(), 600.into(), 600.into()], "Resources" => Dictionary::new(),
        };
        if to_unicode {
            let cmap = concat!("/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-T3 def /CMapType 2 def\n",
                "1 begincodespacerange <00> <FF> endcodespacerange 1 beginbfrange <41> <43> <0041> endbfrange endcmap\n",
                "CMapName currentdict /CMap defineresource pop end end");
            let tu = self
                .d
                .add_object(Stream::new(Dictionary::new(), cmap.as_bytes().to_vec()));
            f.set("ToUnicode", tu);
        }
        self.d.add_object(f)
    }

    /// The box font as a Type 0 font (Identity-H, two-byte codes = glyph ids) over a CIDFontType2;
    /// `cid_to_gid` is its /CIDToGIDMap entry (None: left out).
    pub fn type0_font(&mut self, cid_to_gid: Option<Object>) -> ObjectId {
        let program = font::truetype();
        let file = self.d.add_object(Stream::new(
            dictionary! { "Length1" => program.len() as i64 },
            program,
        ));
        let descriptor = self.d.add_object(dictionary! {
            "Type" => "FontDescriptor", "FontName" => "PaveBoxCID", "Flags" => 32,
            "FontBBox" => vec![0.into(), (-180).into(), (font::ADVANCE as i64).into(), (font::CAP_HEIGHT as i64).into()],
            "ItalicAngle" => 0, "Ascent" => font::ASCENT as i64, "Descent" => font::DESCENT as i64,
            "CapHeight" => font::CAP_HEIGHT as i64, "StemV" => 80, "FontFile2" => file,
        });
        let mut cid = dictionary! {
            "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "PaveBoxCID",
            "CIDSystemInfo" => dictionary! { "Registry" => text_string("Adobe"), "Ordering" => text_string("Identity"), "Supplement" => 0 },
            "FontDescriptor" => descriptor, "DW" => font::ADVANCE as i64,
        };
        if let Some(m) = cid_to_gid {
            cid.set("CIDToGIDMap", m);
        }
        let cid = self.d.add_object(cid);
        let cmap = concat!("/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-UCS def /CMapType 2 def\n",
            "1 begincodespacerange <0000> <FFFF> endcodespacerange 1 beginbfrange <0001> <005F> <0020> endbfrange endcmap\n",
            "CMapName currentdict /CMap defineresource pop end end");
        let tu = self
            .d
            .add_object(Stream::new(Dictionary::new(), cmap.as_bytes().to_vec()));
        self.d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "PaveBoxCID", "Encoding" => "Identity-H",
            "DescendantFonts" => vec![cid.into()], "ToUnicode" => tu })
    }

    /// Sets an entry of a structure element (Alt, ActualText, Lang, A, ...).
    pub fn set(&mut self, elem: ObjectId, key: &str, value: impl Into<Object>) {
        self.elems.get_mut(&elem).unwrap().set(key, value);
    }

    /// A new MCID on `page` owned by `elem` (added to its kids and to the parent tree).
    pub fn mcid(&mut self, elem: ObjectId, page: usize) -> usize {
        let n = self.mcids[page].len();
        self.mcids[page].push(elem.into());
        let pg = self.pages[page];
        // A marked-content reference with /Pg keeps kids valid whatever page the element is on.
        self.kids.entry(elem).or_default().push(Object::Dictionary(
            dictionary! { "Type" => "MCR", "Pg" => pg, "MCID" => n as i64 },
        ));
        n
    }

    /// The marked-content tag for `elem`: its /S, a name's delimiters, white space and '#'
    /// written #xx ("Heading 8" is /Heading#208); Span without /S.
    fn content_tag(&self, elem: ObjectId) -> String {
        self.elems[&elem]
            .get(b"S")
            .and_then(|o| o.as_name())
            .map(|n| {
                n.iter()
                    .map(|&b| {
                        if b > 0x20 && b < 0x7F && !b"()<>[]{}/%#".contains(&b) {
                            (b as char).to_string()
                        } else {
                            format!("#{b:02X}")
                        }
                    })
                    .collect()
            })
            .unwrap_or("Span".into())
    }

    /// Text in `elem`: marked content with an MCID, black on the page, the box font.
    pub fn text(&mut self, elem: ObjectId, page: usize, x: f32, y: f32, size: f32, s: &str) {
        let tag = self.content_tag(elem);
        let mcid = self.mcid(elem, page);
        self.draw(
            page,
            &format!(
                "/{tag} <</MCID {mcid}>> BDC BT /F1 {size} Tf {x} {y} Td {} Tj ET EMC",
                pdf_str(s)
            ),
        );
    }

    /// A paragraph (P) holding one line of text.
    pub fn para(&mut self, parent: Option<ObjectId>, page: usize, y: f32, s: &str) -> ObjectId {
        let p = self.elem(parent, "P");
        self.text(p, page, 72.0, y, 12.0, s);
        p
    }

    /// Text as an artifact.
    pub fn artifact_text(&mut self, page: usize, x: f32, y: f32, s: &str) {
        self.draw(
            page,
            &format!(
                "/Artifact <</Type /Pagination>> BDC BT /F1 10 Tf {x} {y} Td {} Tj ET EMC",
                pdf_str(s)
            ),
        );
    }

    /// An annotation on `page`; with `owner`, linked to it by an OBJR and /StructParent.
    pub fn annot(&mut self, page: usize, mut a: Dictionary, owner: Option<ObjectId>) -> ObjectId {
        a.set("Type", "Annot");
        a.set("P", self.pages[page]);
        let id = self.d.new_object_id();
        if let Some(owner) = owner {
            let key = self.next_parent_key();
            a.set("StructParent", key);
            self.parents.push((key, owner));
            let pg = self.pages[page];
            self.kids.entry(owner).or_default().push(Object::Dictionary(
                dictionary! { "Type" => "OBJR", "Obj" => id, "Pg" => pg },
            ));
        }
        self.d.objects.insert(id, Object::Dictionary(a));
        self.annots[page].push(id.into());
        id
    }

    pub fn next_parent_key(&mut self) -> i64 {
        let k = self.next_parent;
        self.next_parent += 1;
        k
    }

    /// A small RGB image XObject (`w` x `h`, one colour), named /Im<n> in the page's resources.
    pub fn image(&mut self, page: usize, w: i64, h: i64, rgb: [u8; 3]) -> String {
        let data: Vec<u8> = (0..w * h).flat_map(|_| rgb).collect();
        let id = self.d.add_object(Stream::new(dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => w, "Height" => h, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
        }, data));
        let res = &mut self.resources[page];
        if !res.has(b"XObject") {
            res.set("XObject", Dictionary::new());
        }
        let xo = res.get_mut(b"XObject").unwrap().as_dict_mut().unwrap();
        let n = format!("Im{}", xo.len());
        xo.set(n.clone(), id);
        n
    }

    /// A Figure with alternate text showing a 100 x 100 pt image at (x, y).
    pub fn figure(
        &mut self,
        parent: Option<ObjectId>,
        page: usize,
        x: f32,
        y: f32,
        alt: Option<&str>,
    ) -> ObjectId {
        let f = self.elem(parent, "Figure");
        if let Some(alt) = alt {
            self.set(f, "Alt", text_string(alt));
        }
        self.set(f, "A", dictionary! { "O" => "Layout", "Placement" => "Block", "BBox" => rect([x, y, x + 100.0, y + 100.0]) });
        let im = self.image(page, 2, 2, [40, 90, 160]);
        let mcid = self.mcid(f, page);
        self.draw(
            page,
            &format!("/Figure <</MCID {mcid}>> BDC q 100 0 0 100 {x} {y} cm /{im} Do Q EMC"),
        );
        f
    }

    /// Writes the document.
    pub fn finish(mut self) -> Vec<u8> {
        let mut nums: Vec<Object> = Vec::new();
        let mut entries: Vec<(i64, Object)> = Vec::new();
        for (i, page) in self.pages.clone().into_iter().enumerate() {
            let contents = self.d.add_object(Stream::new(
                Dictionary::new(),
                std::mem::take(&mut self.contents[i]),
            ));
            let mut p = dictionary! {
                "Type" => "Page", "Parent" => self.pages_id, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Contents" => contents, "Resources" => self.resources[i].clone(),
            };
            if self.meta.tabs_s {
                p.set("Tabs", "S");
            }
            if !self.annots[i].is_empty() {
                p.set("Annots", self.annots[i].clone());
            }
            if self.tagged && !self.mcids[i].is_empty() {
                let key = self.next_parent_key();
                p.set("StructParents", key);
                let arr = self.d.add_object(Object::Array(self.mcids[i].clone()));
                entries.push((key, arr.into()));
            }
            self.d.objects.insert(page, Object::Dictionary(p));
        }
        let kids: Vec<Object> = self.pages.iter().map(|&p| p.into()).collect();
        let count = kids.len() as i64;
        self.d.objects.insert(
            self.pages_id,
            Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }),
        );
        let outlines = self.meta.outline.clone().map(|title| {
            let outlines = self.d.new_object_id();
            let first_page = self.pages[0];
            let item = self.d.add_object(dictionary! { "Title" => text_string(&title), "Parent" => outlines,
                "Dest" => vec![first_page.into(), "XYZ".into(), 72.into(), 720.into(), 0.into()] });
            self.d.objects.insert(outlines, Object::Dictionary(dictionary! { "Type" => "Outlines", "First" => item, "Last" => item, "Count" => 1 }));
            outlines
        });

        let mut catalog = dictionary! { "Type" => "Catalog", "Pages" => self.pages_id };
        if let Some(o) = outlines {
            catalog.set("Outlines", o);
            catalog.set("PageMode", "UseOutlines");
        }
        if self.tagged {
            for (key, elem) in &self.parents {
                entries.push((*key, (*elem).into()));
            }
            entries.sort_by_key(|e| e.0);
            for (k, v) in entries {
                nums.push(k.into());
                nums.push(v);
            }
            for (id, mut e) in std::mem::take(&mut self.elems) {
                if let Some(k) = self.kids.remove(&id) {
                    e.set(
                        "K",
                        if k.len() == 1 {
                            k.into_iter().next().unwrap()
                        } else {
                            Object::Array(k)
                        },
                    );
                }
                self.d.objects.insert(id, Object::Dictionary(e));
            }
            let parent_tree = self.d.add_object(dictionary! { "Nums" => nums });
            let k: Object = if self.root_kids.is_empty() {
                self.document_elem.into()
            } else {
                Object::Array(
                    std::iter::once(self.document_elem.into())
                        .chain(self.root_kids.iter().cloned())
                        .collect(),
                )
            };
            let mut root = dictionary! { "Type" => "StructTreeRoot", "K" => k, "ParentTree" => parent_tree, "ParentTreeNextKey" => self.next_parent };
            if !self.class_map.is_empty() {
                root.set("ClassMap", self.class_map.clone());
            }
            if !self.role_map.is_empty() {
                root.set("RoleMap", self.role_map.clone());
            }
            if !self.namespaces.is_empty() {
                root.set("Namespaces", self.namespaces.clone());
            }
            self.d.objects.insert(self.root, Object::Dictionary(root));
            catalog.set("StructTreeRoot", self.root);
        }
        if let Some(m) = self.meta.marked {
            catalog.set("MarkInfo", dictionary! { "Marked" => m });
        }
        if let Some(l) = &self.meta.lang {
            catalog.set("Lang", text_string(l));
        }
        if let Some(v) = self.meta.display_doc_title {
            catalog.set("ViewerPreferences", dictionary! { "DisplayDocTitle" => v });
        }
        let xml = match self.meta.xmp_raw.clone() {
            None => Some(xmp(self.meta.xmp_title.as_deref(), self.meta.pdfua_part)),
            Some(raw) => raw,
        };
        if let Some(xml) = xml {
            let metadata = self.d.add_object(Stream::new(
                dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
                xml.into_bytes(),
            ));
            catalog.set("Metadata", metadata);
        }
        if !self.fields.is_empty() {
            catalog.set("AcroForm", dictionary! { "Fields" => self.fields.clone() });
        }
        for (k, v) in self.catalog_extra.iter() {
            catalog.set(k.clone(), v.clone());
        }
        let catalog_id = self.d.add_object(catalog);
        self.d.trailer.set("Root", catalog_id);
        if self.meta.title.is_some() || !self.info_extra.is_empty() {
            let mut info = self.info_extra.clone();
            if let Some(t) = &self.meta.title {
                info.set("Title", text_string(t));
            }
            let info = self.d.add_object(info);
            self.d.trailer.set("Info", info);
        }
        // A fixed file identifier: the same bytes on every run.
        let id = Object::String(b"PAVE-ADA-FIXTURE".to_vec(), StringFormat::Hexadecimal);
        self.d.trailer.set("ID", vec![id.clone(), id]);
        for patch in std::mem::take(&mut self.patches) {
            patch(&mut self.d);
        }
        if let Some(permissions) = self.encrypt {
            let version = lopdf::EncryptionVersion::V2 {
                document: &self.d,
                owner_password: "owner",
                user_password: "",
                key_length: 128,
                permissions,
            };
            let state = lopdf::EncryptionState::try_from(version).unwrap();
            self.d.encrypt(&state).unwrap();
            // The last 16 bytes of /U are arbitrary (ISO 32000-1, 7.6.3.4, algorithm 5) and
            // lopdf makes them random: zeros, so that the file is the same on every run.
            let encrypt = self
                .d
                .trailer
                .get(b"Encrypt")
                .unwrap()
                .as_reference()
                .unwrap();
            if let Ok(Object::String(u, _)) =
                self.d.get_dictionary_mut(encrypt).unwrap().get_mut(b"U")
            {
                u[16..].fill(0);
            }
        }
        let mut bytes = Vec::new();
        self.d.save_to(&mut bytes).unwrap();
        for (from, to) in std::mem::take(&mut self.byte_patches) {
            assert_eq!(from.len(), to.len(), "a byte patch must keep the length");
            let at: Vec<usize> = bytes
                .windows(from.len())
                .enumerate()
                .filter(|(_, w)| *w == from)
                .map(|(i, _)| i)
                .collect();
            assert_eq!(at.len(), 1, "a byte patch must match once");
            bytes[at[0]..at[0] + to.len()].copy_from_slice(to);
        }
        bytes
    }
}

/// XMP with a dc:title and the PDF/UA identifier (either may be left out).
pub fn xmp(title: Option<&str>, pdfua_part: Option<i64>) -> String {
    let title = title.map(|t| format!("<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{t}</rdf:li></rdf:Alt></dc:title>")).unwrap_or_default();
    let ua = pdfua_part
        .map(|p| format!("<pdfuaid:part>{p}</pdfuaid:part>"))
        .unwrap_or_default();
    format!(concat!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n",
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n",
        "<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\">",
        "{}{}</rdf:Description>\n</rdf:RDF></x:xmpmeta>\n<?xpacket end=\"w\"?>"), title, ua)
}

pub struct Fixture {
    pub name: &'static str,
    pub about: &'static str,
    pub build: fn() -> Vec<u8>,
}

/// Makes the `/Length` of the stream that holds `text` smaller than its data.
pub fn with_shorter_length(mut pdf: Vec<u8>, text: &str, by: usize) -> Vec<u8> {
    let find = |pdf: &[u8], what: &str| {
        let mut parts = pdf.windows(what.len());
        parts.rposition(|part| part == what.as_bytes()).unwrap()
    };
    let content = find(&pdf, text);
    let start = find(&pdf[..content], "/Length ") + "/Length ".len();
    let digits = pdf[start..].iter().take_while(|b| b.is_ascii_digit());
    let digits = digits.count();
    let length = std::str::from_utf8(&pdf[start..start + digits]).unwrap();
    let length = length.parse::<usize>().unwrap() - by;
    pdf[start..start + digits].copy_from_slice(format!("{length:0digits$}").as_bytes());
    pdf
}
