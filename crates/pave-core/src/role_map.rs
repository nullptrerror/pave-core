// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `/RoleMap`: which standard structure type a custom type stands for (ISO 32000-1, 14.7.3).

use crate::rules::document::STANDARD_TYPES;
use lopdf::Object;
use std::collections::HashMap;
use std::sync::Arc;

/// Bytes of a structure type name that are read. ISO 32000-1, Annex C, gives 127 as the limit for
/// a name. Many elements can share one name object, so an unlimited one would be copied for each.
const MAX_TYPE_BYTES: usize = 512;

/// The structure type that `name` gives.
pub fn type_name(name: &[u8]) -> String {
    String::from_utf8_lossy(&name[..name.len().min(MAX_TYPE_BYTES)]).into_owned()
}

/// The structure type in the value of `/S` or of an entry of `/RoleMap`.
pub fn structure_type(object: &Object) -> Option<String> {
    object.as_name().ok().map(type_name)
}

fn is_standard(role: &str) -> bool {
    STANDARD_TYPES.contains(&role)
}

/// The level of a heading type past `H6`, which PDF 1.7 does not define: `H7`, `H8`, ...
fn extended_level(role: &str) -> Option<u32> {
    let digits = role.strip_prefix('H')?;
    if digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|&n| n > 6)
}

/// Where the mappings of one name lead.
#[derive(Debug, Clone)]
struct End {
    mapped: Arc<str>,
    extended_level: Option<u32>,
}

/// The entries of `/RoleMap`, each followed to its end once.
#[derive(Debug, Clone, Default)]
pub struct RoleMap {
    entries: HashMap<String, String>,
    ends: HashMap<String, End>,
}

impl RoleMap {
    pub fn new(entries: HashMap<String, String>) -> Self {
        let mut ends: HashMap<String, End> = HashMap::with_capacity(entries.len());
        for start in entries.keys() {
            let mut path: Vec<&str> = Vec::new();
            let mut places: HashMap<&str, usize> = HashMap::new();
            let mut name = start.as_str();
            let stop = |name: &str, extended_level| End {
                mapped: name.into(),
                extended_level,
            };
            let mut end = loop {
                if is_standard(name) {
                    break stop(name, None);
                }
                if let Some(end) = ends.get(name) {
                    break end.clone();
                }
                if let Some(&at) = places.get(name) {
                    // A name on a cycle stands for itself.
                    for round in path.drain(at..) {
                        ends.insert(round.to_string(), stop(round, extended_level(round)));
                    }
                    break stop(name, extended_level(name));
                }
                let Some(next) = entries.get(name) else {
                    break stop(name, extended_level(name));
                };
                places.insert(name, path.len());
                path.push(name);
                name = next;
            };
            for name in path.into_iter().rev() {
                end.extended_level = extended_level(name).or(end.extended_level);
                ends.insert(name.to_string(), end.clone());
            }
        }
        Self { entries, ends }
    }

    /// The type that `role` stands for: a standard type if its mappings lead to one, otherwise
    /// the last name they reach. A standard type stands for itself.
    pub fn mapped<'s>(&'s self, role: &'s str) -> &'s str {
        match self.ends.get(role) {
            Some(end) if !is_standard(role) => &end.mapped,
            _ => role,
        }
    }

    pub fn is_mapped_to_standard(&self, role: &str) -> bool {
        is_standard(self.mapped(role))
    }

    /// The heading level of a numbered heading: that of `H1` to `H6` after mapping, or that of the
    /// first of `H7`, `H8`, ... on the way to another type.
    pub fn heading_level(&self, role: &str) -> Option<u32> {
        if let [b'H', digit @ b'1'..=b'6'] = self.mapped(role).as_bytes() {
            return Some(u32::from(digit - b'0'));
        }
        if is_standard(role) {
            return None;
        }
        match self.ends.get(role) {
            Some(end) => end.extended_level,
            None => extended_level(role),
        }
    }

    /// The names whose own mapping leads to a name that is neither standard nor mapped, sorted.
    pub fn dead_ends(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self
            .entries
            .iter()
            .filter(|(_, to)| !is_standard(to) && !self.entries.contains_key(*to))
            .map(|(from, _)| from.as_str())
            .collect();
        names.sort_unstable();
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(entries: &[(&str, &str)]) -> RoleMap {
        RoleMap::new(
            entries
                .iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect(),
        )
    }

    #[test]
    fn follows_mappings_to_their_end() {
        let roles = map(&[
            ("Body", "Text"),
            ("Text", "P"),
            ("P", "Span"),
            ("Loose", "Nowhere"),
            ("In", "A"),
            ("A", "B"),
            ("B", "A"),
            ("Self", "Self"),
        ]);
        for (role, mapped) in [
            ("Body", "P"),
            ("Text", "P"),
            ("P", "P"),
            ("Loose", "Nowhere"),
            ("Unknown", "Unknown"),
            ("In", "A"),
            ("A", "A"),
            ("B", "B"),
            ("Self", "Self"),
        ] {
            assert_eq!(roles.mapped(role), mapped, "{role}");
            assert_eq!(roles.is_mapped_to_standard(role), mapped == "P", "{role}");
        }
        assert_eq!(roles.dead_ends(), ["Loose"]);
    }

    #[test]
    fn finds_heading_levels() {
        let roles = map(&[
            ("Title", "H2"),
            ("H8", "H3"),
            ("H7", "P"),
            ("Deep", "H9"),
            ("H9", "P"),
            ("H3", "P"),
            ("H10", "H11"),
            ("H11", "H10"),
        ]);
        for (role, level) in [
            ("H1", Some(1)),
            ("H3", Some(3)),
            ("Title", Some(2)),
            ("H8", Some(3)),
            ("H7", Some(7)),
            ("Deep", Some(9)),
            ("H10", Some(10)),
            ("H12", Some(12)),
            ("H", None),
            ("H0", None),
            ("H07", None),
            ("H+7", None),
            ("P", None),
            ("H99999999999", None),
        ] {
            assert_eq!(roles.heading_level(role), level, "{role}");
        }
    }

    #[test]
    fn long_type_names_are_cut() {
        let read = structure_type(&Object::Name(vec![b'A'; 100_000])).expect("a name");
        assert_eq!(read.len(), MAX_TYPE_BYTES);
        assert_eq!(structure_type(&Object::Null), None);
    }
}
