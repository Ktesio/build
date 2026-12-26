//! Cost of being wrong, computed rather than guessed, and the ask / probe /
//! assume policy that follows from it.

use std::collections::BTreeSet;

use ktesio_model::Config;
use serde::Serialize;

use crate::CallIn;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    /// Decide and log it as an assumption with a leash.
    Assume,
    /// Read the code, the graph and past decisions first.
    Probe,
    /// Put it on the slice's one question card.
    Ask,
    /// An active decision already answers it.
    Settled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Cost {
    Cheap,
    Costly,
}

#[derive(Clone, Debug)]
pub struct CallScore {
    pub policy: Policy,
    pub cost: Cost,
    pub leash: u32,
    /// Orders asks when more than fit on the card.
    pub weight: u32,
    /// An ask the repo's `always_ask` tags or the copy rule require: it is
    /// on the card whatever the cap.
    pub must: bool,
    pub why: Vec<String>,
}

/// Hard to undo: schema and data changes, public APIs, money movement, auth,
/// new external dependencies.
const HARD_TAGS: &[&str] = &[
    "schema",
    "migration",
    "data",
    "money",
    "payment",
    "auth",
    "security",
    "public-api",
    "dependency",
    "contract",
];
const HARD_WORDS: &[&str] = &[
    "schema",
    "migration",
    "migrate",
    "database",
    "table",
    "column",
    "public api",
    "endpoint",
    "money",
    "payment",
    "payments",
    "amount",
    "currency",
    "ledger",
    "auth",
    "login",
    "password",
    "token",
    "permission",
    "security",
    "encrypt",
    "dependency",
    "library",
    "vendor",
    "delete data",
    "backfill",
    "contract",
    "webhook",
    "wire format",
    "protocol",
];
/// Product scope and user-facing behaviour.
const DIRECTION_WORDS: &[&str] = &[
    "user-facing",
    "users see",
    "user sees",
    "ui",
    "ux",
    "screen",
    "page",
    "layout",
    "copy",
    "wording",
    "label",
    "message text",
    "scope",
    "pricing",
    "price",
    "plan tier",
    "feature flag",
    "default behaviour",
    "default behavior",
    "onboarding",
];
const COPY_WORDS: &[&str] = &[
    "copy",
    "wording",
    "label",
    "message text",
    "microcopy",
    "translation",
];

/// Assumptions that are cheap to be wrong about get a long leash.
pub const CHEAP_LEASH: u32 = 50;

fn mentions(text: &str, words: &[&str]) -> Vec<String> {
    let t = format!(" {} ", text.to_ascii_lowercase());
    words
        .iter()
        .filter(|w| {
            // Whole words or phrases only.
            t.match_indices(**w).any(|(i, _)| {
                let b = t.as_bytes();
                !b[i - 1].is_ascii_alphanumeric()
                    && b.get(i + w.len())
                        .is_none_or(|c| !c.is_ascii_alphanumeric())
            })
        })
        .map(|w| w.to_string())
        .collect()
}

pub fn score_call(cfg: &Config, c: &CallIn, fan_out: usize, tags: &BTreeSet<String>) -> CallScore {
    let mut why = Vec::new();
    let hard_tags: Vec<&String> = tags
        .iter()
        .filter(|t| HARD_TAGS.contains(&t.as_str()))
        .collect();
    let hard_words = mentions(&c.text, HARD_WORDS);
    let hard = !hard_tags.is_empty() || !hard_words.is_empty();
    if hard {
        let what: Vec<String> = hard_tags
            .iter()
            .map(|t| t.to_string())
            .chain(hard_words)
            .take(3)
            .collect();
        why.push(format!("hard to undo ({})", what.join(", ")));
    }
    let dir_words = mentions(&c.text, DIRECTION_WORDS);
    let direction = c.direction || !dir_words.is_empty();
    if direction {
        why.push("a direction call (scope or user-facing behaviour)".into());
    }
    let copy = tags.contains("copy") || !mentions(&c.text, COPY_WORDS).is_empty();
    if fan_out >= 3 {
        why.push(format!("{fan_out} tasks build on it"));
    }
    let always: Vec<&String> = tags
        .iter()
        .filter(|t| cfg.guard.always_ask.contains(t))
        .collect();
    if !always.is_empty() {
        why.push(format!(
            "always ask in this repo ({})",
            always
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if c.risk {
        why.push("risk raised in triage".into());
    }
    let costly = c.risk || hard || direction || fan_out >= 3;
    let high = c.confidence >= 0.7;
    let cost = if costly { Cost::Costly } else { Cost::Cheap };
    let policy = if !always.is_empty() || copy || c.risk || c.direction {
        if copy && always.is_empty() {
            why.push("user-facing copy is always asked".into());
        }
        Policy::Ask
    } else {
        match (high, costly) {
            (true, false) => Policy::Assume,
            (true, true) => Policy::Assume,
            (false, false) => Policy::Probe,
            (false, true) => Policy::Ask,
        }
    };
    let leash = if costly {
        cfg.guard.leash.max(1)
    } else {
        CHEAP_LEASH
    };
    let weight = fan_out as u32 * 2
        + u32::from(hard) * 5
        + u32::from(direction) * 4
        + u32::from(!always.is_empty()) * 10
        + ((1.0 - c.confidence.clamp(0.0, 1.0)) * 4.0) as u32;
    CallScore {
        policy,
        cost,
        leash,
        weight,
        must: !always.is_empty() || copy,
        why,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(text: &str, conf: f64) -> CallIn {
        CallIn {
            text: text.into(),
            confidence: conf,
            ..Default::default()
        }
    }

    #[test]
    fn policy_table() {
        let cfg = Config::default();
        let none = BTreeSet::new();
        let s = score_call(&cfg, &call("Name the helper fmt_row", 0.9), 1, &none);
        assert_eq!(
            (s.policy, s.cost, s.leash),
            (Policy::Assume, Cost::Cheap, CHEAP_LEASH)
        );
        let s = score_call(
            &cfg,
            &call("Store amounts as integer cents in the ledger table", 0.9),
            1,
            &none,
        );
        assert_eq!(
            (s.policy, s.cost, s.leash),
            (Policy::Assume, Cost::Costly, 2)
        );
        let s = score_call(&cfg, &call("Which helper module to use", 0.4), 1, &none);
        assert_eq!(s.policy, Policy::Probe);
        let s = score_call(
            &cfg,
            &call("Add a column to the users table", 0.4),
            1,
            &none,
        );
        assert_eq!(s.policy, Policy::Ask);
        assert!(!s.must, "a costly ask can wait in the ledger");
        let s = score_call(&cfg, &call("Button label says Export", 0.95), 1, &none);
        assert_eq!(s.policy, Policy::Ask, "copy is asked");
        assert!(s.must, "and never left off the card");
        let s = score_call(&cfg, &call("Helper name", 0.9), 4, &none);
        assert_eq!(s.cost, Cost::Costly, "fan-out");
        let mut cfg2 = Config::default();
        cfg2.guard.always_ask = vec!["money".into()];
        let tags: BTreeSet<String> = ["money".to_string()].into();
        let s = score_call(&cfg2, &call("Round half up", 0.99), 1, &tags);
        assert_eq!(s.policy, Policy::Ask);
        assert!(s.must);
        assert!(mentions("the tablet view", &["table"]).is_empty());
    }
}
