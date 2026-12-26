// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Sentences that go on in another paragraph, texts of a paragraph that are in the wrong order, and
//! texts that only look like that. A character of 10 points is 6 points wide.
use super::builder::{name, pdf_str, text_string, Doc};
use lopdf::{dictionary, Object, ObjectId, Stream};

const LEFT: f32 = 72.0;

/// Lines of an element in a sequence each, from `y` down.
fn lines(
    d: &mut Doc,
    element: ObjectId,
    page: usize,
    (x, y): (f32, f32),
    step: f32,
    text: &[&str],
) {
    for (line, text) in text.iter().enumerate() {
        d.text(element, page, x, y - step * line as f32, 10.0, text);
    }
}

/// A new paragraph with lines that are 14 points apart.
fn paragraph(d: &mut Doc, page: usize, place: (f32, f32), text: &[&str]) {
    let element = d.elem(None, "P");
    lines(d, element, page, place, 14.0, text);
}

/// Shows strings of a paragraph in one sequence, each with its text matrix.
fn strings(d: &mut Doc, page: usize, font: &str, strings: &[([f32; 6], &str)]) -> ObjectId {
    let element = d.elem(None, "P");
    let mcid = d.mcid(element, page);
    let mut shown = format!("/P <</MCID {mcid}>> BDC BT /{font} 1 Tf");
    for ([a, b, c, e, x, y], text) in strings {
        shown.push_str(&format!(" {a} {b} {c} {e} {x} {y} Tm {text} Tj"));
    }
    shown.push_str(" ET EMC");
    d.draw(page, &shown);
    element
}

/// Strings of 10 points that run to the right.
fn level(d: &mut Doc, page: usize, texts: &[(f32, f32, &str)]) {
    let texts: Vec<(f32, f32, String)> =
        texts.iter().map(|&(x, y, s)| (x, y, pdf_str(s))).collect();
    let texts = texts
        .iter()
        .map(|(x, y, s)| ([10.0, 0.0, 0.0, 10.0, *x, *y], s.as_str()));
    strings(d, page, "F1", &texts.collect::<Vec<_>>());
}

/// The box font with other characters in place of the small letters, whose first one is `first`,
/// and `stop` in place of the full stop.
fn other_font(d: &mut Doc, first: char, stop: char) -> ObjectId {
    let font = d.type0_font(Some(name("Identity")));
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-UCS def /CMapType 2 def\n\
        1 begincodespacerange <0000> <FFFF> endcodespacerange 3 beginbfrange <0001> <0001> <0020>\n\
        <000F> <000F> <{:04X}> <0042> <005B> <{:04X}> endbfrange endcmap CMapName currentdict /CMap defineresource pop end end",
        stop as u32, first as u32
    );
    let stream = Stream::new(dictionary! {}, cmap.into_bytes());
    let to_unicode: Object = d.d.add_object(stream).into();
    let entries = d.d.get_dictionary_mut(font).unwrap();
    entries.set("ToUnicode", to_unicode);
    font
}

/// The codes of small letters, blanks and full stops in such a font.
fn codes(text: &str) -> String {
    let codes: String = text.bytes().map(|c| format!("{:04X}", c - 0x1F)).collect();
    format!("<{codes}>")
}

/// Sentences that go on in the next paragraph.
pub fn split() -> Vec<u8> {
    let mut d = Doc::new();

    // At the end of a page
    let first = [
        "The oldest trees of the town stand along the river, where the soil",
        "is deep. People planted them after the great flood, and the roots of",
    ];
    paragraph(&mut d, 0, (LEFT, 100.0), &first);
    let page = d.add_page();
    let second = [
        "the trees have held the bank since then.",
        "Nobody has cut them.",
    ];
    paragraph(&mut d, page, (LEFT, 700.0), &second);

    // Around a picture
    let before = [
        "In spring, the town counts its trees. Volunteers walk through every",
        "street with a map and a pencil. The picture shows one of them, who",
    ];
    paragraph(&mut d, page, (LEFT, 640.0), &before);
    d.figure(None, page, LEFT, 500.0, Some("A person with a map"));
    let after = ["counts the limes at the market."];
    paragraph(&mut d, page, (LEFT, 480.0), &after);

    // Each line is a paragraph, with single and with double spacing. The strings of a line are
    // parts of words.
    let page = d.add_page();
    for (top, step) in [(700.0, 14.0), (600.0, 24.0)] {
        let texts = [
            "Whoever wants to plant a tree in front of their own house needs a",
            "permission, which the town gives for free. The form asks for the",
            "kind of the tree.",
        ];
        for (line, text) in texts.iter().enumerate() {
            let y = top - step * line as f32;
            let (start, end) = text.split_at(4);
            level(&mut d, page, &[(LEFT, y, start), (LEFT + 24.0, y, end)]);
        }
    }

    // In the next column, which is higher up
    let page = d.add_page();
    let left = [
        "Limes grow fast and like the",
        "air of a town. Bees visit them",
        "in June, when the whole street",
    ];
    paragraph(&mut d, page, (LEFT, 600.0), &left);
    let right = ["smells of honey. Oaks need more", "time."];
    paragraph(&mut d, page, (330.0, 700.0), &right);

    // With spaces in place of a sign
    let line = "The sign   stands for the trees that the town has planted this year";
    paragraph(&mut d, page, (LEFT, 400.0), &[line]);
    paragraph(&mut d, page, (LEFT, 386.0), &["and in the year before."]);

    // Each word is a string with a space at its end. The first one is just too long for the line
    // before.
    let line = "The town plants one new tree for each that is cut, and wants";
    paragraph(&mut d, page, (LEFT, 340.0), &[line]);
    let mut x = LEFT;
    let mut words = Vec::new();
    for word in "volunteers to water the new trees in the summer after they are planted"
        .split_inclusive(' ')
    {
        words.push((x, 326.0, word));
        x += 6.0 * word.len() as f32;
    }
    level(&mut d, page, &words);
    d.finish()
}

/// Paragraphs whose texts look like parts of a sentence, but are none.
pub fn whole() -> Vec<u8> {
    let mut d = Doc::new();
    let long = "The gardeners of the town look after trees, lawns and flower beds";
    let mut y = 720.0;
    // Each pair is far from the next one.
    let mut pair = |d: &mut Doc, first: &[&str], second: &str| {
        paragraph(d, 0, (LEFT, y), first);
        let below = y - 14.0 * first.len() as f32;
        paragraph(d, 0, (LEFT, below), &[second]);
        y = below - 40.0;
    };
    // The sentence ends, or the next one starts with a capital letter or a label.
    pair(
        &mut d,
        &["The gardeners of the town look after trees, lawns and flower bed."],
        "iris bulbs are free.",
    );
    pair(&mut d, &[long], "Oaks need more time.");
    pair(&mut d, &[long], "b. trees along the streets");
    // The next word would have had a place in the line.
    pair(
        &mut d,
        &[
            "The gardeners of the town look after trees, lawns and flower beds",
            "and after the paths between them, but not",
        ],
        "after the lake",
    );
    // Short lines, a word between two boxes, and web addresses
    pair(&mut d, &["Department of trees"], "second floor, room 12");
    pair(&mut d, &[long], "or");
    pair(
        &mut d,
        &["The map of all trees is at https://example.com/trees/map/of/town"],
        "https://example.com/trees",
    );
    // Entries of an index
    pair(
        &mut d,
        &["trees along the streets and squares of the inner town 12, 14, 118"],
        "trees in parks 57",
    );

    // Columns that are made with gaps, and with spaces
    let page = d.add_page();
    level(
        &mut d,
        page,
        &[
            (LEFT, 700.0, "oak and beech trees"),
            (260.0, 700.0, "lime and maple trees"),
        ],
    );
    level(
        &mut d,
        page,
        &[(LEFT, 686.0, "pine"), (260.0, 686.0, "yew")],
    );
    paragraph(
        &mut d,
        page,
        (LEFT, 640.0),
        &["oak and beech trees       lime and maple trees"],
    );
    paragraph(
        &mut d,
        page,
        (LEFT, 626.0),
        &["pine                      yew"],
    );

    // Far below, without a picture between the paragraphs
    paragraph(&mut d, page, (LEFT, 560.0), &[long]);
    paragraph(&mut d, page, (LEFT, 500.0), &["that they have planted"]);

    // In another size, and in another part of the document
    paragraph(&mut d, page, (LEFT, 440.0), &[long]);
    let small = d.elem(None, "P");
    d.text(
        small,
        page,
        LEFT,
        426.0,
        8.0,
        "photo by the Department of trees",
    );
    paragraph(&mut d, page, (LEFT, 380.0), &[long]);
    let part = d.elem(None, "Sect");
    let other = d.elem(Some(part), "P");
    lines(
        &mut d,
        other,
        page,
        (LEFT, 366.0),
        14.0,
        &["trees of the year"],
    );
    d.finish()
}

/// Elements that hold two paragraphs, with 22 points between them and 14 between their lines.
pub fn several() -> Vec<u8> {
    let mut d = Doc::new();
    let [first, second] = [
        [
            "The oldest trees of the town stand along the river, where the soil",
            "is deep. People planted them after the great flood.",
        ],
        [
            "In spring, volunteers count the trees. They walk through every",
            "street with a map and a pencil.",
        ],
    ];
    let mut both = |y: f32, above: &[&str], below: &[&str]| {
        let element = d.elem(None, "P");
        lines(&mut d, element, 0, (LEFT, y), 14.0, above);
        let y = y - 14.0 * above.len() as f32 - 8.0;
        lines(&mut d, element, 0, (LEFT, y), 14.0, below);
    };
    both(700.0, &first, &second);
    // One of them has a single line.
    both(
        600.0,
        &["What is a lime?"],
        &[first[0], first[1], second[0]],
    );
    let quote = "is deep. An old song calls them \"the guards of the bank.\"";
    both(
        500.0,
        &[first[0], first[0], quote],
        &["Every child knows it."],
    );
    d.finish()
}

/// Text of several paragraphs that is in other elements than `P`, or right in a part.
pub fn several_in_parts() -> Vec<u8> {
    let mut d = Doc::new();
    let next = d.add_page();
    let long = "The oldest trees of the town stand along the river, where the soil";
    let end = "is deep. People planted them after the great flood.";
    let both = |d: &mut Doc, element: ObjectId, page: usize, y: f32, last: &str| {
        lines(d, element, page, (LEFT, y), 14.0, &[long, long, end]);
        lines(d, element, page, (LEFT, y - 50.0), 14.0, &[last]);
    };
    let part = d.elem(None, "Sect");
    both(&mut d, part, 0, 720.0, "A lime has small leaves.");

    // A program's own name for a box, on two pages
    let story = d.elem(None, "Story");
    both(&mut d, story, 0, 620.0, "An oak has large leaves.");
    both(&mut d, story, next, 720.0, "A birch has a white bark.");

    // A raised number is no line of its own.
    let list = d.elem(None, "L");
    let item = d.elem(Some(list), "LI");
    let body = d.elem(Some(item), "LBody");
    lines(&mut d, body, 0, (LEFT, 520.0), 14.0, &[long, long]);
    d.text(body, 0, 470.0, 510.0, 6.0, "2");
    lines(&mut d, body, 0, (LEFT, 492.0), 14.0, &[end]);
    lines(
        &mut d,
        body,
        0,
        (LEFT, 470.0),
        14.0,
        &["A pine has needles."],
    );

    // Japanese has no capitals, and a full stop of its own.
    let font = other_font(&mut d, '\u{3042}', '\u{3002}');
    d.add_font(0, "J1", font);
    let above = [410.0, 396.0, 382.0].map(|y| (y, "abcdefghijklmnopqrst"));
    let below = [(368.0, "uvwxyz."), (346.0, "tsrqponm.")];
    let texts = above.into_iter().chain(below);
    let texts: Vec<_> = texts
        .map(|(y, s)| ([10.0, 0.0, 0.0, 10.0, LEFT, y], codes(s)))
        .collect();
    let texts: Vec<_> = texts.iter().map(|(at, s)| (*at, s.as_str())).collect();
    let element = strings(&mut d, 0, "J1", &texts);
    d.set(element, "Lang", text_string("ja"));
    d.finish()
}

/// Elements that hold one paragraph, although lines are far from each other.
pub fn one() -> Vec<u8> {
    let mut d = Doc::new();
    let long = "The oldest trees of the town stand along the river, where the soil";
    let end = "is deep. People planted them after the great flood.";
    let mut y = 720.0;
    // Each text with its size, and the distance to the line above it
    let mut paragraph = |texts: &[(f32, f32, &str)]| {
        let element = d.elem(None, "P");
        for &(distance, size, text) in texts {
            y -= distance;
            d.text(element, 0, LEFT, y, size, text);
        }
        y -= 40.0;
    };
    // The sentence goes on, or it has no end.
    let above = [(0.0, 10.0, long), (14.0, 10.0, long)];
    paragraph(&[above[0], above[1], (22.0, 10.0, end)]);
    paragraph(&[above[0], above[1], (22.0, 10.0, "People planted them.")]);
    // All lines have the same distance, or one is only a little further below.
    let above = [(0.0, 10.0, long), (22.0, 10.0, end)];
    paragraph(&[above[0], above[1], (22.0, 10.0, "Nobody has cut them.")]);
    let above = [(0.0, 10.0, long), (14.0, 10.0, long), (14.0, 10.0, end)];
    paragraph(&[
        above[0],
        above[1],
        above[2],
        (17.0, 10.0, "Nobody has cut them."),
    ]);
    // Two lines do not show which distance is the usual one.
    paragraph(&[above[0], above[2], (22.0, 10.0, "Nobody has cut them.")]);
    // A note in smaller type
    paragraph(&[
        above[0],
        above[1],
        above[2],
        (22.0, 7.0, "Photo by the Department of trees."),
    ]);
    d.finish()
}

/// Texts of a paragraph that are read after texts that they are above or in front of.
pub fn wrong_order() -> Vec<u8> {
    let mut d = Doc::new();
    let text = [
        "Water a young tree twice a week.",
        "Use a full can each time.",
        "Do not water it at noon.",
    ];
    let [first, second, third] = text;

    // The second line comes after the third one, on a page that is upright and on one that is turned.
    let element = d.elem(None, "P");
    for (line, text) in [(0, first), (2, third), (1, second)] {
        d.text(element, 0, LEFT, 700.0 - 14.0 * line as f32, 10.0, text);
    }
    let page = d.add_page();
    let turned = d.pages[page];
    d.patches.push(Box::new(move |doc: &mut lopdf::Document| {
        doc.get_dictionary_mut(turned).unwrap().set("Rotate", 90);
    }));
    let up = |line: i32| [0.0, 10.0, -10.0, 0.0, 72.0 + 14.0 * line as f32, 72.0];
    let shown = [first, third, second].map(pdf_str);
    strings(
        &mut d,
        page,
        "F1",
        &[(up(0), &shown[0]), (up(2), &shown[1]), (up(1), &shown[2])],
    );

    // The words of a line come from its end to its start, in a line that is level and in one that
    // goes up by about 10 degrees.
    let page = d.add_page();
    level(
        &mut d,
        page,
        &[
            (228.0, 700.0, "each week."),
            (LEFT, 700.0, "Water the young trees"),
        ],
    );
    let (cos, sin) = (9.848, 1.736);
    let slanted = |along: f32| {
        [
            cos,
            sin,
            -sin,
            cos,
            LEFT + along * cos / 10.0,
            600.0 + along * sin / 10.0,
        ]
    };
    let words = ["twice a week.", "young trees", "Water the"].map(pdf_str);
    strings(
        &mut d,
        page,
        "F1",
        &[
            (slanted(132.0), &words[0]),
            (slanted(60.0), &words[1]),
            (slanted(0.0), &words[2]),
        ],
    );
    d.finish()
}

/// Paragraphs whose texts are in a good order, although one is above or in front of the one before.
pub fn right_order() -> Vec<u8> {
    let mut d = Doc::new();
    // A large initial letter that three lines are beside
    let element = d.elem(None, "P");
    d.text(element, 0, LEFT, 672.0, 48.0, "T");
    let beside = [
        "he oldest tree of the town",
        "is a lime. It stands at the",
        "market.",
    ];
    lines(&mut d, element, 0, (104.0, 700.0), 14.0, &beside);

    // A number that is raised, and the next column
    level(
        &mut d,
        0,
        &[
            (LEFT, 620.0, "The town has 1,200 trees"),
            (216.0, 624.0, "2"),
            (222.0, 620.0, ", most of them limes."),
        ],
    );
    let element = d.elem(None, "P");
    lines(
        &mut d,
        element,
        0,
        (LEFT, 400.0),
        14.0,
        &[
            "Limes grow fast and like the",
            "air of a town. In June, the",
        ],
    );
    lines(
        &mut d,
        element,
        0,
        (330.0, 560.0),
        14.0,
        &["whole street smells of honey."],
    );

    // A text that goes up beside a picture, with single characters
    let up = |y: f32| [0.0, 10.0, -10.0, 0.0, 500.0, y];
    let shown = ["Photo", ":", "A", "lime"].map(pdf_str);
    let places = [100.0, 130.0, 142.0, 154.0].map(up);
    let shown: Vec<([f32; 6], &str)> = places
        .into_iter()
        .zip(shown.iter().map(String::as_str))
        .collect();
    strings(&mut d, 0, "F1", &shown);

    // A text that is read from the right to the left, and whose words are painted in this order
    let page = d.add_page();
    let font = other_font(&mut d, '\u{5D0}', '.');
    d.add_font(page, "H1", font);
    let words = [
        (230.0, codes("abcd")),
        (170.0, codes("efgh ij")),
        (110.0, codes("klm no")),
    ];
    let words = words
        .each_ref()
        .map(|(x, text)| ([10.0, 0.0, 0.0, 10.0, *x, 700.0], text.as_str()));
    let element = strings(&mut d, page, "H1", &words);
    d.set(element, "Lang", text_string("he"));
    d.finish()
}
