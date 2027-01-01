// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `math-tagging/plain-text` (Quality): warns when a non-`Formula` text element contains
//! mathematical formulas typeset with a dedicated math font or Mathematical Alphanumeric symbols
//! alongside relational/algebraic operators or subscripted/superscripted variables instead of being
//! tagged as `Formula` (ISO 14289-1, 7.7; ISO 14289-2, 8.2.5.29; WCAG 2.2, 1.3.1).

use crate::collector::IssueCollector;
use crate::content_model::{union, Leaf, LeafKind, PageContent};
use crate::fasthash::FastMap;
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::artifacted::text;
use crate::rules::contrast::effective_font_size_pt;
use crate::rules::reading_order::{each_sequence, is_in_a_line, turned};
use crate::structure_model::StructureModel;
use std::sync::Arc;

const QUALITY: &[&str] = &["quality"];

/// Normalizes a PDF font name (stripping any 6-letter subset prefix `ABCDEF+`, URL-style `#20`,
/// spaces, hyphens, and underscores) to lowercase ASCII for math-font matching.
fn normalized_font_name(raw: &str) -> String {
    let stripped = raw
        .split_once('+')
        .filter(|(prefix, _)| prefix.len() == 6 && prefix.bytes().all(|b| b.is_ascii_uppercase()))
        .map_or(raw, |(_, rest)| rest);
    let mut out = String::with_capacity(stripped.len());
    let bytes = stripped.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#' && i + 2 < bytes.len() {
            // Skip PDF name hex-escaped whitespace like `#20`.
            if let Ok(code) = u8::from_str_radix(&stripped[i + 1..i + 3], 16) {
                if code.is_ascii_alphanumeric() {
                    out.push((code as char).to_ascii_lowercase());
                }
                i += 3;
                continue;
            }
        }
        let b = bytes[i];
        if b.is_ascii_alphanumeric() {
            out.push((b as char).to_ascii_lowercase());
        }
        i += 1;
    }
    out
}

/// Whether `name` identifies a dedicated mathematical typesetting font (equation editors, TeX/LaTeX
/// math fonts, STIX/OpenType Math fonts). Excludes general `Symbol`/`Wingdings` bullet fonts.
fn is_dedicated_math_font_name(raw: &str) -> bool {
    let n = normalized_font_name(raw);
    if n.is_empty() {
        return false;
    }
    // OpenType / Word / LaTeX dedicated math families.
    if n.contains("cambriamath")
        || n.contains("stixmath")
        || n.contains("stixtwomath")
        || n.contains("stixgeneral")
        || n.contains("latinmodernmath")
        || n.contains("lmmath")
        || n.contains("asanamath")
        || n.contains("xitsmath")
        || n.contains("libertinusmath")
        || n.contains("dejavumath")
        || n.contains("firamath")
        || n.contains("texgyre") && n.contains("math")
        || n.contains("euclidmath")
        || n.contains("euclidsymbol")
        || n.contains("euclidextra")
        || n.contains("mtextra")
        || n.contains("mathematica")
        || n.contains("mathematicalpi")
        || n.contains("mathjax")
        || n.contains("newcmmath")
        || n.contains("gfsneohellenicmath")
    {
        return true;
    }
    // Classic TeX Computer Modern & AMS math fonts (`cmmi10`, `cmsy7`, `cmex10`, `msam10`, `msbm10`).
    for prefix in [
        "cmmi", "cmsy", "cmex", "msam", "msbm", "eufm", "eusm", "euex",
    ] {
        if let Some(rest) = n.strip_prefix(prefix) {
            if rest.is_empty() || rest.bytes().all(|b| b.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

fn leaf_is_math_font(leaf: &Leaf, cache: &mut FastMap<Arc<str>, bool>) -> bool {
    if let Some(id) = leaf.font_object.as_ref() {
        if let Some(&cached) = cache.get(id) {
            return cached;
        }
        let is_math = ["baseFontName", "descendantBaseFontName", "fontName"]
            .iter()
            .filter_map(|k| leaf.font[*k].as_str())
            .any(is_dedicated_math_font_name);
        cache.insert(id.clone(), is_math);
        is_math
    } else {
        ["baseFontName", "descendantBaseFontName", "fontName"]
            .iter()
            .filter_map(|k| leaf.font[*k].as_str())
            .any(is_dedicated_math_font_name)
    }
}

fn is_math_alphanumeric(c: char) -> bool {
    ('\u{1D400}'..='\u{1D7FF}').contains(&c)
}

fn is_greek_letter(c: char) -> bool {
    ('\u{0391}'..='\u{03C9}').contains(&c)
        || matches!(
            c,
            '\u{03D1}' | '\u{03D5}' | '\u{03D6}' | '\u{03F0}' | '\u{03F1}' | '\u{03F5}'
        )
}

fn is_strong_math_operator(c: char) -> bool {
    matches!(
        c,
        '\u{2264}' // ≤
            | '\u{2265}' // ≥
            | '\u{2260}' // ≠
            | '\u{2248}' // ≈
            | '\u{2261}' // ≡
            | '\u{2208}' // ∈
            | '\u{2209}' // ∉
            | '\u{2282}' // ⊂
            | '\u{2286}' // ⊆
            | '\u{2283}' // ⊃
            | '\u{2287}' // ⊇
            | '\u{222A}' // ∪
            | '\u{2229}' // ∩
            | '\u{2211}' // ∑
            | '\u{220F}' // ∏
            | '\u{222B}' // ∫
            | '\u{222E}' // ∮
            | '\u{221A}' // √
            | '\u{2202}' // ∂
            | '\u{2207}' // ∇
            | '\u{221E}' // ∞
            | '\u{2200}' // ∀
            | '\u{2203}' // ∃
            | '\u{221D}' // ∝
            | '\u{22A5}' // ⊥
            | '\u{2225}' // ∥
            | '\u{00B1}' // ±
            | '\u{2213}' // ∓
            | '\u{2212}' // −
    )
}

fn is_ascii_rel_operator(c: char) -> bool {
    matches!(c, '=' | '<' | '>')
}

fn is_ui_bullet_or_arrow(text: &str) -> bool {
    text.chars().all(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '\u{2022}'
                    | '\u{25E6}'
                    | '\u{25AA}'
                    | '\u{25AB}'
                    | '\u{25A0}'
                    | '\u{25A1}'
                    | '\u{2610}'
                    | '\u{2611}'
                    | '\u{2612}'
                    | '\u{2713}'
                    | '\u{2714}'
                    | '\u{2717}'
                    | '\u{2718}'
                    | '\u{2190}'..='\u{21FF}'
            )
    })
}

fn has_math_variable_token(s: &str, is_math_font: bool) -> bool {
    if s.chars()
        .any(|c| is_math_alphanumeric(c) && !c.is_numeric())
        || s.chars().any(is_greek_letter)
    {
        return true;
    }
    if is_math_font {
        let trimmed = s.trim();
        let letters = trimmed.chars().filter(|c| c.is_ascii_alphabetic()).count();
        let total = trimmed.chars().filter(|c| !c.is_whitespace()).count();
        // Short variable identifiers in a dedicated math font (e.g. `V`, `M`, `x`, `uh`, `dl`).
        return (1..=3).contains(&letters) && total <= 4 && letters > 0;
    }
    false
}

/// Resolves the enclosing block-level element owning `elem`, unwrapping inline roles and `NonStruct`.
fn enclosing_block(model: &StructureModel, mut elem: usize) -> usize {
    while model.elements[elem].mapped == "NonStruct" || is_in_a_line(&model.elements[elem].mapped) {
        let Some(parent) = model.elements[elem].parent else {
            break;
        };
        elem = parent;
    }
    elem
}

fn is_excluded_element(model: &StructureModel, elem: usize) -> bool {
    std::iter::once(elem)
        .chain(model.ancestors(elem))
        .any(|idx| {
            let role = model.elements[idx].mapped.as_str();
            matches!(
                role,
                "Formula" | "Figure" | "Artifact" | "Table" | "Code" | "TH" | "TD"
            ) || model.has_visible_text(idx, b"Alt")
                || model.has_visible_text(idx, b"ActualText")
        })
}

struct MathToken {
    bounds: Bounds,
    place: Bounds,
    fs: f64,
    is_math_font: bool,
    has_math_alnum: bool,
    text: String,
}

/// Warns when a plain text block (outside `Formula`, `Figure`, `Table`, `Code`, or `/Alt` /
/// `/ActualText`) contains mathematical formulas typeset with a dedicated math font or
/// Mathematical Alphanumeric symbols paired with algebraic operators and/or subscripted variables.
pub fn check_untagged_formulas(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    if !model.has_root() {
        return;
    }
    let mut font_cache: FastMap<Arc<str>, bool> = FastMap::default();
    // Fast whole-document pre-check: skip immediately if no visible text leaf uses a dedicated
    // math font or Mathematical Alphanumeric Unicode symbols.
    let mut any_math_signal = false;
    'prescan: for page in pages {
        for leaf in &page.leaves {
            if leaf.kind != LeafKind::Text || leaf.artifact || leaf.invisible {
                continue;
            }
            if leaf_is_math_font(leaf, &mut font_cache) {
                any_math_signal = true;
                break 'prescan;
            }
            for s in 0..leaf.string_count() {
                if text(leaf, s).any(|part| part.chars().any(is_math_alphanumeric)) {
                    any_math_signal = true;
                    break 'prescan;
                }
            }
        }
    }
    if !any_math_signal {
        return;
    }

    let mut per_block: FastMap<(usize, usize), Vec<MathToken>> = FastMap::default();
    each_sequence(model, pages, |page_idx, leaves, element| {
        let block = enclosing_block(model, element);
        if !matches!(
            model.elements[block].mapped.as_str(),
            "P" | "LBody" | "Caption" | "BlockQuote"
        ) {
            return;
        }
        if is_excluded_element(model, element) {
            return;
        }
        let page = &pages[page_idx];
        let rot = page.rotation;
        for &li in leaves {
            let leaf = &page.leaves[li];
            if leaf.kind != LeafKind::Text || leaf.artifact || leaf.invisible {
                continue;
            }
            let fs = effective_font_size_pt(leaf);
            if !fs.is_finite() || fs < 3.0 {
                continue;
            }
            let is_math_font = leaf_is_math_font(leaf, &mut font_cache);
            for s in 0..leaf.string_count() {
                let Some(place) = leaf.bounds(s).map(Bounds::in_order) else {
                    continue;
                };
                if !place.is_finite() {
                    continue;
                }
                let raw: String = text(leaf, s).collect();
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let has_math_alnum = trimmed.chars().any(is_math_alphanumeric);
                let bounds = turned(&place, rot);
                per_block
                    .entry((page_idx, block))
                    .or_default()
                    .push(MathToken {
                        bounds,
                        place,
                        fs,
                        is_math_font,
                        has_math_alnum,
                        text: trimmed.to_string(),
                    });
            }
        }
    });

    let mut keys: Vec<(usize, usize)> = per_block.keys().copied().collect();
    keys.sort_unstable();

    for key @ (page_idx, block) in keys {
        let Some(tokens) = per_block.get(&key) else {
            continue;
        };
        if tokens.len() < 4 {
            continue;
        }
        // Must have at least one non-bullet math-font or math-alphanumeric run.
        let math_indices: Vec<usize> = tokens
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                (t.is_math_font || t.has_math_alnum) && !is_ui_bullet_or_arrow(&t.text)
            })
            .map(|(i, _)| i)
            .collect();
        if math_indices.len() < 2 {
            continue;
        }

        let mut math_vars = 0usize;
        let mut strong_ops = 0usize;
        let mut ascii_rel_ops = 0usize;
        let mut scripted_vars = 0usize;
        let mut math_bounds: Option<Bounds> = None;
        let mut snippet = String::new();

        // Pre-mark which tokens are horizontally near a math-font/math-alnum token on the same line.
        let near_math = |idx: usize| -> bool {
            let t = &tokens[idx];
            let mid = 0.5 * (t.bounds.bottom + t.bounds.top);
            let start = idx.saturating_sub(6);
            let end = (idx + 7).min(tokens.len());
            (start..end).any(|j| {
                let o = &tokens[j];
                if !(o.is_math_font || o.has_math_alnum) || is_ui_bullet_or_arrow(&o.text) {
                    return false;
                }
                let omid = 0.5 * (o.bounds.bottom + o.bounds.top);
                let dx = (t.bounds.left - o.bounds.right)
                    .max(o.bounds.left - t.bounds.right)
                    .max(0.0);
                (mid - omid).abs() <= 0.9 * t.fs.max(o.fs) && dx <= 3.0 * t.fs.max(o.fs)
            })
        };

        for (i, t) in tokens.iter().enumerate() {
            let is_math_tok =
                (t.is_math_font || t.has_math_alnum) && !is_ui_bullet_or_arrow(&t.text);
            if is_math_tok {
                if has_math_variable_token(&t.text, t.is_math_font) {
                    math_vars += 1;
                }
                math_bounds = union(math_bounds, t.place);
                if snippet.chars().count() < 48 {
                    if !snippet.is_empty() && !snippet.ends_with(' ') {
                        snippet.push(' ');
                    }
                    snippet.push_str(&t.text);
                }
            }
            if is_math_tok || near_math(i) {
                let s_ops = t
                    .text
                    .chars()
                    .filter(|&c| is_strong_math_operator(c))
                    .count();
                strong_ops += s_ops;
                let a_ops = t.text.chars().filter(|&c| is_ascii_rel_operator(c)).count();
                if a_ops > 0 && near_math(i) {
                    ascii_rel_ops += a_ops;
                }
            }
            // Detect subscript/superscript immediately following a larger math-font or math-var base.
            if i > 0 {
                let prev = &tokens[i - 1];
                let prev_is_base = (prev.is_math_font || prev.has_math_alnum)
                    && !is_ui_bullet_or_arrow(&prev.text)
                    && has_math_variable_token(&prev.text, prev.is_math_font);
                if prev_is_base && t.fs <= 0.80 * prev.fs {
                    let dx = t.bounds.left - prev.bounds.right;
                    let dy_bottom = (prev.bounds.bottom - t.bounds.bottom).abs();
                    let dy_top = (t.bounds.top - prev.bounds.top).abs();
                    let shifted = dy_bottom >= 0.08 * prev.fs || dy_top >= 0.08 * prev.fs;
                    if (-0.3 * prev.fs..=1.0 * prev.fs).contains(&dx) && shifted {
                        scripted_vars += 1;
                        math_bounds = union(math_bounds, t.place);
                    }
                }
            }
        }

        let total_ops = strong_ops + ascii_rel_ops;
        let is_formula =
            (scripted_vars >= 2 && total_ops >= 1) || (math_vars >= 3 && total_ops >= 2);
        if !is_formula {
            continue;
        }
        let clipped: String = snippet.chars().take(48).collect();
        let place =
            Occurrence::at(Some(pages[page_idx].page_number), math_bounds).in_element(block);
        collector.add_issue(
            "math-tagging/plain-text",
            "Mathematical formula is tagged as plain text instead of Formula",
            "warning",
            QUALITY,
            place.about(format!(
                "Formula expression {} is in element {} without a Formula tag",
                quoted(clipped.trim()),
                model.elements[block].mapped
            )),
        );
    }
}
