//! Consistency of the parity data with the inventory: registry coverage, review statuses,
//! exclusions and status records.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::data::Parity;

/// Allowed exclusion categories.
pub const CATEGORIES: &[&str] = &["deprecated", "browser", "etf"];

/// Excluded entries and cases, as sets.
pub struct Exclusions {
    /// Excluded entry ids.
    pub entries: HashSet<String>,
    /// Excluded registry cases.
    pub cases: HashSet<(String, String)>,
}

/// Splits `<function id>:<case>` on its last colon (case keys never contain one).
pub fn split_case(full: &str) -> Option<(&str, &str)> {
    full.rsplit_once(':')
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
        .replace('\\', "/")
}

/// Checks the parity data and returns the problems found, plus the exclusion sets.
pub fn check(root: &Path, p: &Parity) -> (Vec<String>, Exclusions) {
    let mut problems = Vec::new();
    let inv = &p.inventory;
    let reg = &p.registry;

    // Exclusions.
    let mut ex_entries = HashSet::new();
    for e in &p.excluded.entry {
        if inv.get(&e.id).is_none() {
            problems.push(format!("excluded.toml: unknown inventory id {}", e.id));
        }
        if !CATEGORIES.contains(&e.category.as_str()) {
            problems.push(format!(
                "excluded.toml: {} has category {} (allowed: deprecated, browser, etf)",
                e.id, e.category
            ));
        }
        if e.reason.trim().is_empty() {
            problems.push(format!("excluded.toml: {} has no reason", e.id));
        }
        if !ex_entries.insert(e.id.clone()) {
            problems.push(format!("excluded.toml: {} listed twice", e.id));
        }
    }
    let mut ex_cases = HashSet::new();
    for c in &p.excluded.case {
        if !reg.fns.get(&c.registry).is_some_and(|f| f.cases.contains_key(&c.case)) {
            problems.push(format!(
                "excluded.toml: unknown registry case {}:{}",
                c.registry, c.case
            ));
        }
        if !CATEGORIES.contains(&c.category.as_str()) {
            problems.push(format!(
                "excluded.toml: case {}:{} has category {}",
                c.registry, c.case, c.category
            ));
        }
        if c.reason.trim().is_empty() {
            problems.push(format!("excluded.toml: case {}:{} has no reason", c.registry, c.case));
        }
        if !ex_cases.insert((c.registry.clone(), c.case.clone())) {
            problems.push(format!("excluded.toml: case {}:{} listed twice", c.registry, c.case));
        }
    }
    // The cases of an excluded function are excluded with it.
    for (fid, f) in &reg.fns {
        if ex_entries.contains(fid) {
            for key in f.cases.keys() {
                ex_cases.insert((fid.clone(), key.clone()));
            }
        }
    }
    for k in &p.excluded.kept {
        if inv.get(&k.id).is_none() {
            problems.push(format!("excluded.toml: kept entry {} is not in the inventory", k.id));
        }
        if ex_entries.contains(&k.id) {
            problems.push(format!("excluded.toml: kept entry {} is also excluded", k.id));
        }
        for c in &k.cases {
            let known = split_case(c).is_some_and(|(f, key)| ex_cases.contains(&(f.to_string(), key.to_string())));
            if !known {
                problems.push(format!(
                    "excluded.toml: kept entry {} names case {c}, which is not an excluded case",
                    k.id
                ));
            }
        }
    }

    // Registry files match their source.
    for (path, source) in &reg.sources {
        let expected = format!("parity/registry/{source}.toml");
        if rel(root, path) != expected {
            problems.push(format!(
                "{}: source is {source}, expected file {expected}",
                rel(root, path)
            ));
        }
    }

    // Registry coverage: every top-level function has an entry, every nested one a description.
    let mut nested_seen: HashMap<&str, HashSet<String>> = HashMap::new();
    for e in &inv.entries {
        if e.kind != "js.function" {
            continue;
        }
        if e.is_nested_fn() {
            let root_id = inv.root_fn(&e.id);
            let key =
                e.id.strip_prefix(root_id)
                    .and_then(|s| s.strip_prefix('/'))
                    .unwrap_or(&e.id)
                    .to_string();
            match reg.fns.get(root_id) {
                Some(f) if f.nested.get(&key).is_some_and(|d| !d.trim().is_empty()) => {}
                Some(_) => problems.push(format!(
                    "registry: nested function {} has no description in {root_id}",
                    e.id
                )),
                None => {}
            }
            nested_seen.entry(root_id).or_default().insert(key);
        } else {
            match reg.fns.get(&e.id) {
                None => problems.push(format!("registry: function {} has no entry", e.id)),
                Some(f) => {
                    if !f.read {
                        problems.push(format!("registry: {} is not marked read", e.id));
                    }
                    if f.summary.trim().is_empty() {
                        problems.push(format!("registry: {} has no summary", e.id));
                    }
                    if f.cases.is_empty() {
                        problems.push(format!("registry: {} has no case", e.id));
                    }
                    if f.lines.split_once('-').is_none() {
                        problems.push(format!("registry: {} has lines {:?}", e.id, f.lines));
                    }
                    for (k, v) in &f.cases {
                        if v.trim().is_empty() {
                            problems.push(format!("registry: {}:{k} is empty", e.id));
                        }
                    }
                }
            }
        }
    }
    for (fid, f) in &reg.fns {
        match inv.get(fid) {
            Some(e) if e.kind == "js.function" && !e.is_nested_fn() => {}
            _ => problems.push(format!("registry: {fid} is not a top-level function of the inventory")),
        }
        let seen = nested_seen.get(fid.as_str());
        for key in f.nested.keys() {
            if !seen.is_some_and(|s| s.contains(key)) {
                problems.push(format!(
                    "registry: {fid} describes nested function {key}, which the inventory does not have"
                ));
            }
        }
    }

    // Manual review: every item has a covered status pointing to existing cases.
    let mut reviewed = HashSet::new();
    for r in &p.review {
        if r.status != "covered" {
            problems.push(format!(
                "review.toml: {} has status {:?} (only \"covered\" is accepted)",
                r.id, r.status
            ));
        }
        match reg.fns.get(&r.registry) {
            None => problems.push(format!(
                "review.toml: {} points to unknown registry function {}",
                r.id, r.registry
            )),
            Some(f) => {
                if r.cases.is_empty() {
                    problems.push(format!("review.toml: {} lists no case", r.id));
                }
                for c in &r.cases {
                    if !f.cases.contains_key(c) {
                        problems.push(format!("review.toml: {} names unknown case {}:{c}", r.id, r.registry));
                    }
                }
            }
        }
        if !reviewed.insert(r.id.clone()) {
            problems.push(format!("review.toml: {} listed twice", r.id));
        }
    }
    for m in &inv.manual_review {
        if !reviewed.contains(&m.id) {
            problems.push(format!("review.toml: manual-review item {} has no status", m.id));
        }
    }
    for r in &p.review {
        if !inv.manual_review.iter().any(|m| m.id == r.id) {
            problems.push(format!(
                "review.toml: {} is not a manual-review item of the inventory",
                r.id
            ));
        }
    }

    // Status records.
    let mut done_ids: HashMap<&str, &Path> = HashMap::new();
    for (path, d) in &p.done {
        let file = rel(root, path);
        if d.ids.is_empty() {
            problems.push(format!("{file}: a done record lists no id"));
        }
        if d.rust.is_empty() {
            problems.push(format!("{file}: done record {:?} names no Rust symbol", d.ids.first()));
        }
        for id in &d.ids {
            if inv.get(id).is_none() {
                problems.push(format!("{file}: unknown inventory id {id}"));
            }
            if ex_entries.contains(id) {
                problems.push(format!("{file}: {id} is excluded, it cannot be done"));
            }
            if let Some(other) = done_ids.insert(id, path) {
                problems.push(format!("{file}: {id} is already done in {}", rel(root, other)));
            }
        }
    }

    (
        problems,
        Exclusions {
            entries: ex_entries,
            cases: ex_cases,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_cases_on_the_last_colon() {
        assert_eq!(
            split_case("js:lib/structures/Message.js#Message.get:cleanContent:emojis"),
            Some(("js:lib/structures/Message.js#Message.get:cleanContent", "emojis"))
        );
        assert_eq!(
            split_case("Client.getMessages:query"),
            Some(("Client.getMessages", "query"))
        );
        assert_eq!(split_case("nocase"), None);
    }
}
