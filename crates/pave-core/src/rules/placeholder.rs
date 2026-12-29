// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Texts that programs or templates put in place of a description, such as `Insert alt text here`.
//! Whether any other text fits needs a person.

/// What says only that there is a picture, with or without a number after it: `Figure 3`. A field
/// for a description can have that name, but no picture.
const PICTURES: &[&str] = &[
    "description",
    "beschreibung",
    "image",
    "img",
    "picture",
    "pic",
    "photo",
    "photograph",
    "figure",
    "fig",
    "graphic",
    "graphics",
    "myfigure",
    "myimage",
    "shape",
    "object",
    "text box",
    "textbox",
    "rectangle",
    "group",
    // German, French, Spanish, Italian, Portuguese, Dutch, Swedish, Norwegian, Danish, Polish
    "bild",
    "grafik",
    "abbildung",
    "abb",
    "foto",
    "imagen",
    "figura",
    "immagine",
    "imagem",
    "afbeelding",
    "figuur",
    "bilde",
    "billede",
    "obraz",
    "rysunek",
    // Russian, Ukrainian, Chinese, Japanese, Korean
    "изображение",
    "рисунок",
    "картинка",
    "зображення",
    "图片",
    "图像",
    "圖片",
    "画像",
    "図",
    "그림",
];

/// What says only that there is a form field, with or without a number after it: `Text7`.
const FIELDS: &[&str] = &[
    "text",
    "text field",
    "textfield",
    "text box",
    "textbox",
    "field",
    "form field",
    "formfield",
    "check box",
    "checkbox",
    "radio button",
    "radiobutton",
    "button",
    "combo box",
    "combobox",
    "list box",
    "listbox",
    "dropdown",
    "drop down",
    "dropdown list",
    "tooltip",
    "tool tip",
    "fill",
    "textfeld",
    "kontrollkästchen",
    "optionsfeld",
    "schaltfläche",
    "champ",
    "campo",
];

/// What stands where a description should be.
const FILLERS: &[&str] = &[
    "alt",
    "alt text",
    "alternative text",
    "alternate text",
    "alternative description",
    "alternate description",
    "alt description",
    "description here",
    "some description",
    "some text",
    "text here",
    "your text here",
    "your description here",
    "image description",
    "picture description",
    "placeholder",
    "place holder",
    "placeholder text",
    "placeholder image",
    "place holder image",
    "undefined",
    "null",
    "nan",
    "unnamed",
    "untitled",
    "no alt text",
    "no alternative text",
    "missing alt text",
    "no description",
    "todo",
    "tbd",
    "xxx",
    "lorem ipsum",
    "alternativtext",
    "platzhalter",
    "texte alternatif",
    "texto alternativo",
    "testo alternativo",
    "alternatieve tekst",
];

/// How an instruction for the author starts, and what it asks for.
const ORDERS: [&str; 5] = ["insert ", "enter ", "add ", "type ", "write "];
const ORDERED: [&str; 6] = [
    "alt text",
    "alternative text",
    "alternate text",
    "alt-text",
    "text here",
    "description here",
];

/// Compare the entire title. A document about making presentations or a work of art
/// called "Untitled" can include the same words in a descriptive title.
pub(super) fn is_title_placeholder(text: &str) -> bool {
    if text.len() > 96 {
        return false;
    }
    let title = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    matches!(
        title.as_str(),
        "untitled"
            | "untitled document"
            | "untitled design"
            | "untitled presentation"
            | "powerpoint presentation"
            | "présentation powerpoint"
            | "title of your event"
    ) || title
        .split_once(" (use style: ")
        .is_some_and(|(name, style)| {
            name.ends_with("title") && style.strip_suffix(')') == Some(name)
        })
}

/// Whether a figure has `text` in place of an alternative text.
pub fn is_no_description(text: &str) -> bool {
    is_placeholder(text, PICTURES)
}

/// Whether a form field has `text` in place of a name for people.
pub fn is_no_name(text: &str) -> bool {
    is_placeholder(text, FIELDS) || is_path(text.trim())
}

fn is_placeholder(text: &str, kinds: &[&str]) -> bool {
    /// No placeholder is longer than this.
    const LONGEST: usize = 100;
    let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    if text.len() > LONGEST {
        return false;
    }
    // Leaders and rules, but not a single dash, which can be a minus sign.
    if text.chars().all(|c| matches!(c, '.' | '_'))
        || text.len() > 1 && text.bytes().all(|b| b == b'-')
    {
        return true;
    }
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    let text = words.join(" ");
    let text = text.trim_matches(|c: char| {
        matches!(
            c,
            '.' | ',' | ':' | ';' | '!' | '?' | '*' | '"' | '\'' | '<' | '>'
        ) || matches!(c, '(' | ')' | '[' | ']' | '{' | '}')
    });
    if FILLERS.contains(&text)
        || ORDERS.iter().any(|order| text.starts_with(order))
            && ORDERED.iter().any(|what| text.contains(what))
    {
        return true;
    }
    let kind = text.trim_end_matches(|c: char| c.is_ascii_digit());
    let kind = kind.trim_end_matches([' ', '.', '_', '-', '#']);
    kinds.contains(&kind) || kind.len() < text.len() && FILLERS.contains(&kind)
}

/// Whether `text` is the path of a field in a form that a program made, such as
/// `topmostSubform[0].Page1[0].f1_01[0]`.
fn is_path(text: &str) -> bool {
    let is_step = |step: &str| {
        let Some((name, number)) = step.strip_suffix(']').and_then(|step| step.split_once('['))
        else {
            return false;
        };
        let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '#');
        !name.is_empty()
            && name.chars().all(is_name)
            && !number.is_empty()
            && number.bytes().all(|b| b.is_ascii_digit())
    };
    text.split('.').all(is_step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_no_descriptions() {
        for text in [
            "image",
            "Figure",
            "Fig. 2",
            "fig1",
            "Picture 12",
            "Insert alt text here",
            ".",
            "...",
            "----",
            "Alternate Description",
            "Description",
            "Enter a description here.",
            "[Alt text]",
            "undefined",
            "Bild 3",
            "Place holder image",
            "Some text",
            "图片 1",
            "xxx",
            " Image \0",
        ] {
            assert!(is_no_description(text), "{text}");
        }
        for text in [
            "3",
            "-",
            "+",
            "?",
            "x",
            "Logo",
            "A picture of a dog",
            "Dog image",
            "Figure 3: Sales",
            "Seal",
            "Figure of a man",
            "Group of people",
            "Enter",
            "Insert coin",
            "Text",
            "...and so on",
            "Alto",
            "Add the description of the parcel",
            "The",
        ] {
            assert!(!is_no_description(text), "{text}");
        }
    }

    #[test]
    fn placeholders_are_no_names_of_fields() {
        for text in [
            "undefined",
            "undefined_2",
            ".",
            "Text1",
            "Check Box 7",
            "textbox",
            "Field4",
            "tooltip",
            "button1",
            "topmostSubform[0].Page1[0].f1_01[0]",
            "form1[0].#subform[0].Date[1]",
        ] {
            assert!(is_no_name(text), "{text}");
        }
        for text in [
            "Email",
            "Name",
            "Date",
            "First name",
            "Other",
            "Room [1]",
            "[1]",
            "Line 4",
            "Check here",
            "Text of the message",
            "Enter the text of your message",
            "Enter date signed",
            "Year 1",
            "P.O. box",
            "dd.mm.yyyy",
            "Address 2",
            "Description",
        ] {
            assert!(!is_no_name(text), "{text}");
        }
    }
}
