//! Milestone of every inventory entry and registry case (see `parity/milestones.toml`).

use std::collections::HashMap;

use regex::Regex;

use crate::data::{Entry, Inventory, Parity};

/// Milestone index: 1 for the first milestone of `milestones.toml`, 0 for none.
pub type Ms = usize;

/// The milestone of every entry and registry case.
pub struct Assignment {
    /// Milestone ids in order (`names[i - 1]` is milestone `i`).
    pub names: Vec<String>,
    /// Milestone titles in order.
    pub titles: Vec<String>,
    /// Last finished milestone.
    pub current: Ms,
    /// Milestone of each entry (by index in the inventory); `None` when no rule matched.
    pub entry: Vec<Option<Ms>>,
    /// Anchor of each entry, for messages.
    pub anchor: Vec<String>,
    /// Milestone of each registry case (`(function id, case)`); `None` when unassigned.
    pub case: HashMap<(String, String), Option<Ms>>,
}

impl Assignment {
    /// The milestone index of a milestone id, or of `current`, `all` and `m0`.
    pub fn parse_scope(&self, scope: &str) -> Result<Ms, String> {
        match scope {
            "current" => Ok(self.current),
            "all" => Ok(self.names.len()),
            "m0" => Ok(0),
            _ => self
                .names
                .iter()
                .position(|n| n == scope)
                .map(|i| i + 1)
                .ok_or_else(|| format!("unknown milestone {scope}")),
        }
    }

    /// Display name of a milestone index.
    pub fn name(&self, ms: Ms) -> &str {
        if ms == 0 { "m0" } else { &self.names[ms - 1] }
    }
}

struct DtsIndex<'a> {
    /// (class name, member name) -> top-level JavaScript function id.
    methods: HashMap<(&'a str, &'a str), &'a str>,
    /// Class name -> JavaScript class id.
    classes: HashMap<&'a str, &'a str>,
    /// Class name -> parent class name.
    parents: HashMap<&'a str, &'a str>,
}

impl<'a> DtsIndex<'a> {
    fn new(inv: &'a Inventory) -> Self {
        let mut methods = HashMap::new();
        let mut classes = HashMap::new();
        let mut parents = HashMap::new();
        for e in &inv.entries {
            match e.kind.as_str() {
                "js.class" => {
                    if let Some(name) = e.str("name") {
                        classes.insert(name, e.id.as_str());
                        if let Some(parent) = e
                            .fields
                            .get("extends")
                            .and_then(|v| v.as_array())
                            .and_then(|a| a.first())
                            .and_then(|v| v.as_str())
                        {
                            parents.insert(name, parent);
                        }
                    }
                }
                "js.function" if !e.is_nested_fn() => {
                    if let Some((_, member)) = e.id.split_once('#')
                        && let Some((class, name)) = member.split_once('.')
                    {
                        methods.insert((class, name), e.id.as_str());
                    }
                }
                _ => {}
            }
        }
        Self {
            methods,
            classes,
            parents,
        }
    }

    /// The JavaScript function that implements `class.member`, searching parent classes.
    fn method(&self, class: &'a str, member: &str) -> Option<&'a str> {
        let mut current = class;
        for _ in 0..16 {
            if let Some(id) = self.methods.get(&(current, member)) {
                return Some(id);
            }
            current = self.parents.get(current)?;
        }
        None
    }
}

/// `dts:class:Guild#method:createChannel(...)~2/param:x` -> ("Guild", "createChannel").
fn dts_member(id: &str) -> Option<(&str, &str)> {
    let rest = id.strip_prefix("dts:class:")?;
    let (class, member) = rest.split_once('#')?;
    let member = member.split('/').next()?;
    let name = member
        .strip_prefix("method:")
        .or_else(|| member.strip_prefix("prop:"))?;
    let name = name.split(['(', '~']).next()?;
    Some((class, name))
}

fn prefix_before<'a>(id: &'a str, seps: &[char]) -> &'a str {
    id.find(seps).map_or(id, |i| &id[..i])
}

fn anchor(inv: &Inventory, dts: &DtsIndex<'_>, e: &Entry) -> String {
    let root = |id: &str| inv.root_fn(id).to_string();
    let file_anchor = |e: &Entry| format!("file:{}", e.str("file").unwrap_or("?"));
    match e.kind.as_str() {
        "js.function" => root(&e.id),
        "js.param_access" | "js.field_assign" | "js.emit" | "js.rest_call" | "js.throw" | "js.defaults" => {
            e.str("function").map_or_else(|| e.id.clone(), root)
        }
        "js.jsdoc_arg" | "js.jsdoc_prop" => match e.str("owner") {
            Some(owner) if inv.get(owner).is_some_and(|o| o.kind == "js.function") => root(owner),
            Some(owner) => owner.to_string(),
            None => e.id.clone(),
        },
        "js.require" | "js.module_export" => e.str("function").map_or_else(|| file_anchor(e), root),
        "js.static_prop" => {
            e.id.split_once(".static:")
                .map_or(e.id.as_str(), |(c, _)| c)
                .to_string()
        }
        "dts.method" | "dts.constructor" | "dts.param" | "dts.param_field" if e.id.starts_with("dts:interface:") => {
            let name = e.id.strip_prefix("dts:interface:").unwrap_or(&e.id);
            format!("dts:interface:{}", prefix_before(name, &['.', '<']))
        }
        "dts.method" | "dts.constructor" | "dts.param" | "dts.param_field" => match dts_member(&e.id) {
            Some((class, name)) => dts
                .method(class, name)
                .map(root)
                .unwrap_or_else(|| format!("dts:class:{class}")),
            None => e.id.clone(),
        },
        "dts.property" | "dts.property_field" => match dts_member(&e.id) {
            Some((class, _)) => dts
                .classes
                .get(class)
                .map_or_else(|| format!("dts:class:{class}"), |c| (*c).to_string()),
            None => e.id.clone(),
        },
        "dts.interface" | "dts.field" => {
            let name = e.id.strip_prefix("dts:interface:").unwrap_or(&e.id);
            format!("dts:interface:{}", prefix_before(name, &['.', '<']))
        }
        "dts.type" | "dts.type_literal" | "dts.type_field" => {
            let name = e.id.strip_prefix("dts:type:").unwrap_or(&e.id);
            format!("dts:type:{}", prefix_before(name, &['.', '=', '<']))
        }
        "dts.constant" => {
            let name = e.id.strip_prefix("dts:constants:").unwrap_or(&e.id);
            format!("dts:constants:{}", prefix_before(name, &['.', '[']))
        }
        "dts.event" | "dts.event_arg" => prefix_before(&e.id, &['/', '~']).to_string(),
        _ => e.id.clone(),
    }
}

fn compile(pattern: &str, what: &str) -> Result<Regex, String> {
    Regex::new(pattern).map_err(|err| format!("milestones.toml: bad {what} regex {pattern}: {err}"))
}

/// Computes the milestone of every entry and registry case.
pub fn assign(p: &Parity) -> Result<Assignment, String> {
    let m = &p.milestones;
    let names: Vec<String> = m.milestone.iter().map(|x| x.id.clone()).collect();
    let titles: Vec<String> = m.milestone.iter().map(|x| x.title.clone()).collect();
    let index = |id: &str| -> Result<Ms, String> {
        names
            .iter()
            .position(|n| n == id)
            .map(|i| i + 1)
            .ok_or_else(|| format!("milestones.toml: unknown milestone {id}"))
    };
    let current = if m.current == "m0" { 0 } else { index(&m.current)? };

    let mut rules = Vec::new();
    for r in &m.rule {
        rules.push((compile(&r.anchor, "anchor")?, index(&r.milestone)?));
    }
    let mut case_rules = Vec::new();
    for r in &m.case_rule {
        case_rules.push((compile(&r.case, "case")?, index(&r.milestone)?));
    }
    let mut entry_rules = Vec::new();
    for r in &m.entry_rule {
        entry_rules.push((compile(&r.id, "id")?, index(&r.milestone)?));
    }
    let classify = |anchor: &str| rules.iter().find(|(re, _)| re.is_match(anchor)).map(|&(_, ms)| ms);

    let inv = &p.inventory;
    let dts = DtsIndex::new(inv);
    let mut entry = Vec::with_capacity(inv.entries.len());
    let mut anchors = Vec::with_capacity(inv.entries.len());
    for e in &inv.entries {
        let a = anchor(inv, &dts, e);
        let by_id = entry_rules.iter().find(|(re, _)| re.is_match(&e.id)).map(|&(_, ms)| ms);
        entry.push(by_id.or_else(|| classify(&a)));
        anchors.push(a);
    }

    let mut case = HashMap::new();
    for (fid, f) in &p.registry.fns {
        let fn_ms = classify(inv.root_fn(fid));
        for key in f.cases.keys() {
            let full = format!("{fid}:{key}");
            let ms = case_rules
                .iter()
                .find(|(re, _)| re.is_match(&full))
                .map(|&(_, ms)| ms)
                .or(fn_ms);
            case.insert((fid.clone(), key.clone()), ms);
        }
    }

    Ok(Assignment {
        names,
        titles,
        current,
        entry,
        anchor: anchors,
        case,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dts_members() {
        assert_eq!(
            dts_member("dts:class:Guild#method:createChannel(name,type,options)~2/param:name"),
            Some(("Guild", "createChannel"))
        );
        assert_eq!(
            dts_member("dts:class:Base#method:static:getCreatedAt(id)"),
            Some(("Base", "static:getCreatedAt"))
        );
        assert_eq!(dts_member("dts:class:Guild#prop:shard"), Some(("Guild", "shard")));
        assert_eq!(dts_member("dts:interface:Embed.title"), None);
    }

    #[test]
    fn cuts_names() {
        assert_eq!(prefix_before("Embed.title", &['.', '<']), "Embed");
        assert_eq!(
            prefix_before("ProvisionalAccountAuthTypes=\"OIDC\"", &['.', '=', '<']),
            "ProvisionalAccountAuthTypes"
        );
        assert_eq!(prefix_before("Plain", &['.']), "Plain");
    }
}
