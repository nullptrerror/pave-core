// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! A structure element finds its content by the stream and the marked-content identifier. That
//! only works if an identifier stands for one sequence of its stream
//! (`file-syntax/marked-content-repeated`), and if a form with such content is painted only once
//! (`reused-form`, ISO 14289-1, 7.20).

use crate::collector::IssueCollector;
use crate::content_model::PageContent;
use crate::fasthash::{FastMap, FastSet};
use crate::models::{Bounds, Occurrence};
use crate::rules::artifacted::SequenceBounds;
use crate::structure_model::StructureModel;

const UA: &[&str] = &["pdfua"];

/// A painting of a form on a page.
#[derive(Default)]
struct Painting {
    identifiers: FastSet<i64>,
    /// The page of the first painting, if this is another one.
    first: Option<u32>,
    bounds: Option<Bounds>,
}

fn stream_name(id: &str) -> String {
    id.replace(':', " ")
}

pub fn check_marked_identifiers(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    // For each form, the page that it was first painted on
    let mut forms: FastMap<&str, u32> = Default::default();
    let mut repeated_in_forms: FastSet<(&str, i64)> = Default::default();
    for page in pages {
        let number = page.page_number;
        let mut sequences = SequenceBounds::new(page);
        let mut repeated: FastSet<i64> = Default::default();
        let mut paintings: Vec<Painting> = Vec::new();
        let mut current: FastMap<&str, usize> = Default::default();
        for record in &page.marked {
            let (Some(mcid), Some(owner)) = (record["mcid"].as_i64(), record["ownerId"].as_str())
            else {
                continue;
            };
            if !model.owner_attached(owner) {
                continue;
            }
            let form = record["streamObjectId"].as_str();
            let seq = record["seq"].as_u64().unwrap_or(0);
            if record["repeated"] == true {
                let is_new = match form {
                    Some(form) => repeated_in_forms.insert((form, mcid)),
                    None => repeated.insert(mcid),
                };
                if is_new {
                    let place = form.map_or("the content of the page".to_string(), |form| {
                        format!("the form {}", stream_name(form))
                    });
                    collector.add_issue(
                        "file-syntax/marked-content-repeated",
                        "Marked-content identifier is used more than once in the same content \
                         (ISO 32000-1, 14.7.4.2)",
                        "failed",
                        UA,
                        Occurrence {
                            context: Some(format!("Identifier {mcid} is used again in {place}")),
                            ..Occurrence::at(Some(number), sequences.of(seq))
                        },
                    );
                }
            }
            let Some(form) = form else { continue };
            // Sequences of one painting have different identifiers, or the walk marked them.
            let is_same = record["repeated"] == true
                || current
                    .get(form)
                    .is_some_and(|&at| !paintings[at].identifiers.contains(&mcid));
            if !is_same {
                current.insert(form, paintings.len());
                paintings.push(Painting {
                    first: forms.get(form).copied(),
                    ..Painting::default()
                });
                forms.entry(form).or_insert(number);
            }
            let Some(painting) = current.get(form).map(|&at| &mut paintings[at]) else {
                continue;
            };
            painting.identifiers.insert(mcid);
            if painting.first.is_some() {
                painting.bounds = match (painting.bounds, sequences.of(seq)) {
                    (Some(a), Some(b)) => Some(Bounds::new(
                        a.left.min(b.left),
                        a.bottom.min(b.bottom),
                        a.right.max(b.right),
                        a.top.max(b.top),
                    )),
                    (a, b) => a.or(b),
                };
            }
        }
        for painting in paintings {
            let Some(first) = painting.first else {
                continue;
            };
            collector.add_issue(
                "reused-form/tagged-content",
                "Form with tagged content is painted more than once",
                "failed",
                UA,
                Occurrence {
                    context: Some(format!("The form is first painted on page {first}")),
                    ..Occurrence::at(Some(number), painting.bounds)
                },
            );
        }
    }
}
