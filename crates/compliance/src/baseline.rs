//! The compliance baseline: the recorded per-case diff count that CI holds
//! carcimaid to.
//!
//! Each corpus case the oracle renders is recorded with the number of
//! structural differences between carcimaid's SVG and the oracle's (uncapped),
//! or `ERR` when carcimaid cannot render it. A run is checked against the
//! baseline case by case:
//!
//! - a case whose count rises, or that rendered before and now errors, is a
//!   **regression**;
//! - a case whose count falls, or that errored before and now renders, is an
//!   **improvement**, which must be recorded (regenerate the file) so the
//!   ratchet only ever moves forward.
//!
//! The file is plain TSV (`case-id <TAB> diffs|ERR`), sorted by case id, so a
//! pull request's effect on compliance reads straight off its diff.

use std::collections::BTreeMap;
use std::fmt;

/// What a run produced for one case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Both sides rendered; this many structural differences (0 is a pass).
    Diffs(usize),
    /// carcimaid could not render the case (or emitted an unparseable SVG).
    Error,
}

impl Outcome {
    /// Is `self` worse than `before`?
    fn worse_than(self, before: Outcome) -> bool {
        match (before, self) {
            (Outcome::Diffs(a), Outcome::Diffs(b)) => b > a,
            (Outcome::Diffs(_), Outcome::Error) => true,
            (Outcome::Error, _) => false,
        }
    }
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Outcome::Diffs(n) => write!(f, "{n}"),
            Outcome::Error => f.write_str("ERR"),
        }
    }
}

/// Per-case outcomes, keyed by case id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Baseline(pub BTreeMap<String, Outcome>);

impl Baseline {
    /// Parse the TSV form. Blank lines and `#` comments are skipped.
    pub fn parse(text: &str) -> Result<Baseline, String> {
        let mut map = BTreeMap::new();
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (id, value) = line
                .split_once('\t')
                .ok_or_else(|| format!("line {}: expected `<case-id>\\t<diffs|ERR>`", i + 1))?;
            let outcome = match value.trim() {
                "ERR" => Outcome::Error,
                n => Outcome::Diffs(
                    n.parse()
                        .map_err(|_| format!("line {}: bad diff count `{n}`", i + 1))?,
                ),
            };
            map.insert(id.trim().to_string(), outcome);
        }
        Ok(Baseline(map))
    }

    /// The TSV form, with a header comment.
    pub fn to_tsv(&self) -> String {
        let mut s = String::from(
            "# carcimaid compliance baseline: structural differences per corpus case\n\
             # against the pinned mermaid oracle (ERR = carcimaid cannot render it).\n\
             # CI fails if a case gets worse, or better without this file being updated.\n\
             # Regenerate: cargo run --release -p compliance -- --write-baseline compliance-baseline.tsv\n",
        );
        for (id, outcome) in &self.0 {
            s.push_str(&format!("{id}\t{outcome}\n"));
        }
        s
    }
}

/// One case whose outcome moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub id: String,
    /// `None` for a case not in the baseline.
    pub before: Option<Outcome>,
    pub after: Outcome,
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.before {
            Some(b) => write!(f, "{}: {} -> {}", self.id, b, self.after),
            None => write!(f, "{}: new -> {}", self.id, self.after),
        }
    }
}

/// The result of checking a run against a baseline.
#[derive(Debug, Clone, Default)]
pub struct Check {
    /// Cases that got worse.
    pub regressions: Vec<Change>,
    /// Cases that got better (the baseline is stale).
    pub improvements: Vec<Change>,
    /// Cases the run produced that the baseline doesn't list.
    pub added: Vec<Change>,
    /// Cases the run covered that the baseline lists but that produced no
    /// comparison (e.g. the oracle failed on them).
    pub missing: Vec<String>,
}

impl Check {
    /// True when the run matches the baseline exactly.
    pub fn is_clean(&self) -> bool {
        self.regressions.is_empty()
            && self.improvements.is_empty()
            && self.added.is_empty()
            && self.missing.is_empty()
    }
}

/// Compare `current` (the outcomes of the cases in `covered`) with `baseline`.
/// Baseline entries for cases outside `covered` (e.g. filtered out) are
/// ignored.
pub fn check(baseline: &Baseline, current: &Baseline, covered: &[String]) -> Check {
    let mut out = Check::default();
    for id in covered {
        let before = baseline.0.get(id).copied();
        match (before, current.0.get(id).copied()) {
            (Some(b), Some(a)) if a.worse_than(b) => out.regressions.push(Change {
                id: id.clone(),
                before,
                after: a,
            }),
            (Some(b), Some(a)) if b != a => out.improvements.push(Change {
                id: id.clone(),
                before,
                after: a,
            }),
            (Some(_), Some(_)) => {}
            (None, Some(a)) => out.added.push(Change {
                id: id.clone(),
                before: None,
                after: a,
            }),
            (Some(_), None) => out.missing.push(id.clone()),
            (None, None) => {}
        }
    }
    out
}

/// `baseline` with the cases in `covered` replaced by their `current`
/// outcomes (dropped where the run produced none). Other entries are kept, so
/// a filtered run updates only its own cases.
pub fn updated(baseline: &Baseline, current: &Baseline, covered: &[String]) -> Baseline {
    let mut map = baseline.0.clone();
    for id in covered {
        match current.0.get(id) {
            Some(o) => map.insert(id.clone(), *o),
            None => map.remove(id),
        };
    }
    Baseline(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(entries: &[(&str, Outcome)]) -> Baseline {
        Baseline(entries.iter().map(|(k, v)| (k.to_string(), *v)).collect())
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn round_trips_tsv() {
        let base = b(&[("a/x", Outcome::Diffs(3)), ("b/y", Outcome::Error)]);
        assert_eq!(Baseline::parse(&base.to_tsv()).unwrap(), base);
    }

    #[test]
    fn rejects_malformed_lines() {
        assert!(Baseline::parse("a/x 3\n").is_err());
        assert!(Baseline::parse("a/x\tlots\n").is_err());
    }

    #[test]
    fn classifies_changes() {
        let base = b(&[
            ("same", Outcome::Diffs(2)),
            ("worse", Outcome::Diffs(2)),
            ("better", Outcome::Diffs(2)),
            ("broke", Outcome::Diffs(0)),
            ("fixed", Outcome::Error),
            ("gone", Outcome::Diffs(1)),
            ("filtered", Outcome::Diffs(9)),
        ]);
        let cur = b(&[
            ("same", Outcome::Diffs(2)),
            ("worse", Outcome::Diffs(3)),
            ("better", Outcome::Diffs(1)),
            ("broke", Outcome::Error),
            ("fixed", Outcome::Diffs(7)),
            ("new", Outcome::Diffs(4)),
        ]);
        let covered = ids(&["same", "worse", "better", "broke", "fixed", "gone", "new"]);
        let c = check(&base, &cur, &covered);
        let names = |v: &[Change]| v.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        assert_eq!(names(&c.regressions), ids(&["worse", "broke"]));
        assert_eq!(names(&c.improvements), ids(&["better", "fixed"]));
        assert_eq!(names(&c.added), ids(&["new"]));
        assert_eq!(c.missing, ids(&["gone"]));
        assert!(!c.is_clean());

        let up = updated(&base, &cur, &covered);
        assert_eq!(up.0.get("worse"), Some(&Outcome::Diffs(3)));
        assert_eq!(up.0.get("new"), Some(&Outcome::Diffs(4)));
        assert_eq!(up.0.get("gone"), None);
        assert_eq!(up.0.get("filtered"), Some(&Outcome::Diffs(9)));
        assert!(check(&up, &cur, &covered).missing.is_empty());
    }

    #[test]
    fn identical_run_is_clean() {
        let base = b(&[("a", Outcome::Diffs(1)), ("b", Outcome::Error)]);
        assert!(check(&base, &base, &ids(&["a", "b"])).is_clean());
    }
}
