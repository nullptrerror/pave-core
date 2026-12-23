// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Files about the places that a report gives for its findings.
use super::builder::{rect, text_string};
use super::cases::basic;
use lopdf::{dictionary, Object, Stream};

/// A table without header cells, with a row at the bottom of a page and one at the top of the next.
pub fn table_on_two_pages() -> Vec<u8> {
    let mut d = basic();
    let next = d.add_page();
    let table = d.elem(None, "Table");
    for (page, x, y) in [(0, 470.0, 70.0), (next, 45.0, 690.0)] {
        let row = d.elem(Some(table), "TR");
        for column in 0..2 {
            let cell = d.elem(Some(row), "TD");
            d.text(cell, page, x + 40.0 * column as f32, y, 12.0, "Cell");
        }
    }
    d.finish()
}

/// Boxes that are neither tagged nor artifacts: `few` on the first page, one of them only
/// outlined, and `many` on the next.
pub fn untagged_boxes(few: usize, many: usize) -> Vec<u8> {
    let mut d = basic();
    let next = d.add_page();
    d.draw(0, "2 w 100 500 200 0 re S");
    for (page, count) in [(0, few - 1), (next, many)] {
        let boxes = (0..count).map(|n| {
            let (x, y) = (72 + 10 * (n % 40), 400 - 10 * (n / 40) as i64);
            format!("{x} {y} 5 5 re f\n")
        });
        d.draw(page, &boxes.collect::<String>());
    }
    d.finish()
}

/// A figure without alternative text that consists of two lines.
pub fn figure_of_lines() -> Vec<u8> {
    let mut d = basic();
    let figure = d.elem(None, "Figure");
    let mcid = d.mcid(figure, 0);
    let lines = "4 w 100 500 m 300 500 l S 200 400 m 200 600 l S";
    d.draw(0, &format!("/Figure <</MCID {mcid}>> BDC {lines} EMC"));
    d.finish()
}

/// Two links that are not tagged, in the same place and to different pages of the web.
pub fn links_in_one_place() -> Vec<u8> {
    let mut d = basic();
    for uri in ["https://example.com/a", "https://example.com/b"] {
        let to = dictionary! { "S" => "URI", "URI" => text_string(uri) };
        let border: Vec<Object> = vec![0.into(), 0.into(), 0.into()];
        let link = dictionary! { "Subtype" => "Link", "Border" => border, "A" => to,
        "Contents" => text_string("Example"), "Rect" => rect([72.0, 598.0, 120.0, 612.0]) };
        d.annot(0, link, None);
    }
    d.finish()
}

/// Content that is not tagged in a form that is turned by 45 degrees: a text, a box, and an image.
pub fn turned_form() -> Vec<u8> {
    let mut d = basic();
    let image = d.image(0, 2, 2, [40, 90, 160]);
    let mut resources = d.resources[0].clone();
    resources.set("Font", dictionary! { "F1" => d.font });
    let content = format!(
        "BT /F1 20 Tf 0 0 Td (Turned) Tj ET 0 50 100 20 re f q 100 0 0 20 0 100 cm /{image} Do Q"
    );
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let turn: Vec<Object> = [half, half, -half, half, 300.0, 200.0]
        .iter()
        .map(|&v| Object::Real(v))
        .collect();
    let form = d.d.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form", "Matrix" => turn, "Resources" => resources,
            "BBox" => rect([-10.0, -10.0, 200.0, 200.0]),
        },
        content.into_bytes(),
    ));
    let objects = d.resources[0].get_mut(b"XObject").unwrap();
    objects.as_dict_mut().unwrap().set("Turned", form);
    d.draw(0, "/Turned Do");
    d.finish()
}
