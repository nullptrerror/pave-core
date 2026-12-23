// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Texts on pictures in the image formats that JPEG does not cover. `images/make.py` makes the
//! pictures.
use super::builder::name;
use super::cases::basic;
use lopdf::{dictionary, Dictionary, Object, Stream};

/// The entries of `/DecodeParms` for a fax picture. `k` says how its lines are coded.
fn fax(k: i64) -> Dictionary {
    dictionary! { "K" => k, "Columns" => 96, "Rows" => 24 }
}

/// Each picture is dark on the left and light on the right, and so are the two texts on it. The
/// JPEG 2000 pictures show a gradient, and the others only black and white.
pub fn texts_on_pictures() -> Vec<u8> {
    let pictures: [(&[u8], &str, Option<Dictionary>); 7] = [
        (include_bytes!("images/lossless.jp2"), "JPXDecode", None),
        (include_bytes!("images/lossy.jp2"), "JPXDecode", None),
        (
            include_bytes!("images/group4.fax"),
            "CCITTFaxDecode",
            Some(fax(-1)),
        ),
        (
            include_bytes!("images/group3.fax"),
            "CCITTFaxDecode",
            Some(fax(0)),
        ),
        (
            include_bytes!("images/group3-2d.fax"),
            "CCITTFaxDecode",
            Some(fax(4)),
        ),
        (
            include_bytes!("images/arithmetic.jbig2"),
            "JBIG2Decode",
            None,
        ),
        (include_bytes!("images/mmr.jbig2"), "JBIG2Decode", None),
    ];
    let mut d = basic();
    let mut objects = Dictionary::new();
    for (n, (data, filter, parameters)) in pictures.into_iter().enumerate() {
        let on_gradient = filter == "JPXDecode";
        let mut image = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 96, "Height" => 24,
            "Filter" => name(filter),
        };
        if !on_gradient {
            image.set("ColorSpace", "DeviceGray");
            image.set("BitsPerComponent", 1);
        }
        if let Some(parameters) = parameters {
            image.set("DecodeParms", parameters);
        }
        let stream = Stream::new(image, data.to_vec()).with_compression(false);
        let resource = format!("Picture{n}");
        objects.set(resource.as_str(), Object::Reference(d.d.add_object(stream)));
        let y = 560 - 70 * n;
        d.draw(
            0,
            &format!("/Artifact BMC q 240 0 0 60 72 {y} cm /{resource} Do Q EMC"),
        );
        let (on_dark, on_light) = if on_gradient {
            ("0.6 g", "0.4 g")
        } else {
            ("0.4 g", "0.6 g")
        };
        for (x, gray, text) in [
            (80.0, on_dark, "Dark side"),
            (230.0, on_light, "Light side"),
        ] {
            let p = d.elem(None, "P");
            d.draw(0, gray);
            d.text(p, 0, x, (y + 25) as f32, 12.0, text);
        }
        d.draw(0, "0 g");
    }
    d.resources[0].set("XObject", objects);
    d.finish()
}
