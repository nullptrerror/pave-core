// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The success criteria that the WCAG result is about, and which of them a scan looked at.

use crate::issues::references;
use serde::{Deserialize, Serialize};

/// The version and the level of WCAG that the result is about. It covers WCAG 2.1 AA too: version
/// 2.2 has all of its criteria but 4.1.1, which it calls always met.
pub const VERSION: &str = "2.2";
pub const LEVEL: &str = "AA";

/// How the clauses of WCAG in [`crate::issues::RULES`] start.
pub const PREFIX: &str = "WCAG 2.2, ";

/// The criteria of WCAG 2.2 at the levels A and AA, and whether a rule can find that a file breaks
/// them, or everything that a person has to judge. No rule covers a criterion completely.
const CRITERIA: [(&str, &str, bool); 55] = [
    ("1.1.1", "A", true),
    ("1.2.1", "A", true),
    ("1.2.2", "A", true),
    ("1.2.3", "A", true),
    ("1.2.4", "AA", false),
    ("1.2.5", "AA", true),
    ("1.3.1", "A", true),
    ("1.3.2", "A", true),
    ("1.3.3", "A", false),
    ("1.3.4", "AA", false),
    ("1.3.5", "AA", false),
    ("1.4.1", "A", true),
    ("1.4.2", "A", true),
    ("1.4.3", "AA", true),
    ("1.4.4", "AA", false),
    ("1.4.5", "AA", false),
    ("1.4.10", "AA", false),
    ("1.4.11", "AA", true),
    ("1.4.12", "AA", false),
    ("1.4.13", "AA", false),
    ("2.1.1", "A", false),
    ("2.1.2", "A", false),
    ("2.1.4", "A", false),
    ("2.2.1", "A", false),
    ("2.2.2", "A", true),
    ("2.3.1", "A", true),
    ("2.4.1", "A", false),
    ("2.4.2", "A", true),
    ("2.4.3", "A", true),
    ("2.4.4", "A", true),
    ("2.4.5", "AA", false),
    ("2.4.6", "AA", false),
    ("2.4.7", "AA", false),
    ("2.4.11", "AA", false),
    ("2.5.1", "A", false),
    ("2.5.2", "A", false),
    ("2.5.3", "A", false),
    ("2.5.4", "A", false),
    ("2.5.7", "AA", false),
    ("2.5.8", "AA", false),
    ("3.1.1", "A", true),
    ("3.1.2", "AA", true),
    ("3.2.1", "A", true),
    ("3.2.2", "A", false),
    ("3.2.3", "AA", false),
    ("3.2.4", "AA", false),
    ("3.2.6", "A", false),
    ("3.3.1", "A", false),
    ("3.3.2", "A", false),
    ("3.3.3", "AA", false),
    ("3.3.4", "AA", false),
    ("3.3.7", "A", false),
    ("3.3.8", "AA", false),
    ("4.1.2", "A", true),
    ("4.1.3", "AA", false),
];

/// Criteria about many things, of which the rules only look at one: tagged texts below each other,
/// links within a text, form fields, and films. A document without them can still have others, such
/// as charts, or fields that a script hides and shows.
const FOR_ONE_THING: [&str; 5] = ["1.3.2", "1.4.1", "1.4.11", "2.2.2", "2.3.1"];

/// Which criteria a scan looked at, by number.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    /// Rules looked at something in the document that these are about. A person has to judge what
    /// no rule can, such as whether an alternative text says what the picture shows.
    pub partly_checked: Vec<String>,
    /// There are rules for these, but the document has nothing that they are about.
    pub nothing_to_check: Vec<String>,
    /// Nothing was checked for these: there is no rule, its rules are only about something that the
    /// document does not have, or the scan was not finished.
    pub not_checked: Vec<String>,
}

/// A set of criteria.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Criteria(u64);

impl Criteria {
    /// Those that the rule or finding `id` is about.
    pub fn of(id: &str) -> Self {
        let cited = references(id).iter().filter_map(|c| c.strip_prefix(PREFIX));
        let numbers = cited.filter_map(|clause| clause.split(' ').next());
        let places = numbers.filter_map(|n| CRITERIA.iter().position(|(number, ..)| *number == n));
        Self(places.fold(0, |set, at| set | 1 << at))
    }

    pub fn add(&mut self, others: Self) {
        self.0 |= others.0;
    }

    /// What a scan covered that looked at these criteria. If it was not finished, nobody knows
    /// whether the document has something for the others.
    pub fn coverage(self, finished: bool) -> Coverage {
        let mut coverage = Coverage::default();
        for (at, (number, _, has_rule)) in CRITERIA.iter().enumerate() {
            let list = if self.0 & 1 << at != 0 {
                &mut coverage.partly_checked
            } else if *has_rule && finished && !FOR_ONE_THING.contains(number) {
                &mut coverage.nothing_to_check
            } else {
                &mut coverage.not_checked
            };
            list.push(number.to_string());
        }
        coverage
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::issues::RULES;

    #[test]
    fn every_cited_criterion_is_known_with_its_level() {
        // Advice only, which is about no result.
        const ENHANCED: &str = "1.4.6 (AAA)";
        for (rule, clauses) in RULES {
            for clause in clauses.iter().filter(|c| c.starts_with("WCAG")) {
                let cited = clause.strip_prefix(PREFIX).expect("the version");
                let is_known = CRITERIA
                    .iter()
                    .any(|(number, level, _)| cited == format!("{number} ({level})"));
                assert!(is_known || cited == ENHANCED, "{clause} of {rule}");
            }
        }
    }

    #[test]
    fn the_criteria_are_in_order() {
        let key = |number: &str| -> Vec<u32> {
            let parts = number
                .split('.')
                .map(|part| part.parse().expect("a number"));
            parts.collect()
        };
        assert!(CRITERIA.is_sorted_by(|a, b| key(a.0) < key(b.0)));
        let of_level = |level| CRITERIA.iter().filter(|c| c.1 == level).count();
        assert_eq!((of_level("A"), of_level("AA")), (31, 24));
    }

    #[test]
    fn an_unfinished_scan_does_not_say_that_there_is_nothing_to_check() {
        let looked_at = Criteria::of("page-language/missing");
        let finished = looked_at.coverage(true);
        assert_eq!(finished.partly_checked, ["3.1.1"]);
        assert!(finished.nothing_to_check.contains(&"4.1.2".to_string()));
        assert!(finished.nothing_to_check.contains(&"1.2.2".to_string()));
        for number in ["1.2.4", "1.4.1", "1.4.11", "2.3.1"] {
            assert!(finished.not_checked.contains(&number.to_string()));
        }
        let unfinished = looked_at.coverage(false);
        assert_eq!(unfinished.partly_checked, ["3.1.1"]);
        assert!(unfinished.nothing_to_check.is_empty());
        assert_eq!(unfinished.not_checked.len(), 54);
    }
}
