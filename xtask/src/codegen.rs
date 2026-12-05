//! `cargo xtask gen`: files generated from the inventory, so that their expectations come from
//! Eris and not from the hand that writes the port.
//!
//! - `src/constants.rs`: every group of `lib/Constants.js` (deprecated values excluded);
//! - `tests/constants.rs`: one test per group comparing every Rust value with Constants.js;
//! - `parity/status/constants.toml`: the status records of the constant entries.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

use serde::Deserialize;
use serde_json::Value;

use crate::data::Parity;

#[derive(Deserialize)]
struct GroupConfig {
    rust: String,
    form: String,
    #[serde(default)]
    serde: Option<String>,
    #[serde(default)]
    enum_name: Option<String>,
    #[serde(default)]
    rename: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct ConstantsConfig {
    group: BTreeMap<String, GroupConfig>,
}

/// One generated file: path relative to the repository root and content.
pub struct GenFile {
    /// Path relative to the repository root.
    pub path: &'static str,
    /// Content.
    pub content: String,
}

/// A constant value as read from the inventory.
#[derive(Clone)]
enum ConstValue {
    Number(u64),
    Str(String),
}

impl ConstValue {
    fn from_json(v: &Value) -> Option<Self> {
        match v {
            Value::Number(n) => n.as_u64().map(ConstValue::Number),
            Value::String(s) => Some(ConstValue::Str(s.clone())),
            Value::Object(o) => o
                .get("bigint")
                .and_then(Value::as_str)
                .and_then(|s| s.parse().ok())
                .map(ConstValue::Number),
            _ => None,
        }
    }
}

/// `GUILD_TEXT` -> `GuildText`, `guild_subscription` -> `GuildSubscription`, `jpg` -> `Jpg`.
pub fn upper_camel(name: &str) -> String {
    let mut out = String::new();
    let parts: Vec<&str> = if name.contains('_') || name.chars().all(|c| !c.is_lowercase()) {
        name.split('_').collect()
    } else {
        vec![name]
    };
    for part in parts.into_iter().filter(|p| !p.is_empty()) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            if part.chars().any(|c| c.is_lowercase()) && !name.contains('_') {
                out.push_str(chars.as_str());
            } else {
                out.push_str(&chars.as_str().to_lowercase());
            }
        }
    }
    out
}

/// `guildMembers` -> `GUILD_MEMBERS`, `sendTTSMessages` -> `SEND_TTS_MESSAGES`; names already in
/// upper case are kept.
pub fn screaming(name: &str) -> String {
    if !name.chars().any(|c| c.is_lowercase()) {
        return name.to_string();
    }
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && c.is_uppercase() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            if prev.is_lowercase() || prev.is_ascii_digit() || (prev.is_uppercase() && next_lower) {
                out.push('_');
            }
        }
        out.extend(c.to_uppercase());
    }
    out
}

/// `ChannelTypes` -> `channel_types`.
pub fn snake(name: &str) -> String {
    screaming(name).to_lowercase()
}

fn rust_string(s: &str) -> String {
    format!("{s:?}")
}

struct Item {
    /// Eris name (`GUILD_TEXT`, `guildMembers`, or the array element itself).
    name: String,
    value: ConstValue,
    /// Inventory ids proven by this item.
    ids: Vec<String>,
}

struct Group {
    name: String,
    cfg: GroupConfig,
    items: Vec<Item>,
    /// Inventory ids of the group itself.
    group_ids: Vec<String>,
}

fn rustfmt(root: &Path, code: &str) -> Result<String, String> {
    let mut child = Command::new("rustfmt")
        .args(["--edition", "2024", "--config-path"])
        .arg(root.join("rustfmt.toml"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("rustfmt: {e}"))?;
    child
        .stdin
        .take()
        .ok_or("rustfmt: no stdin")?
        .write_all(code.as_bytes())
        .map_err(|e| format!("rustfmt: {e}"))?;
    let out = child.wait_with_output().map_err(|e| format!("rustfmt: {e}"))?;
    if !out.status.success() {
        return Err(format!("rustfmt failed:\n{}", String::from_utf8_lossy(&out.stderr)));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("rustfmt: {e}"))
}

/// A top-level scalar constant: its name, value and inventory ids.
type Scalar = (String, u64, Vec<String>);

fn groups(p: &Parity, excluded: &HashSet<String>, cfg: ConstantsConfig) -> Result<(Vec<Group>, Vec<Scalar>), String> {
    let inv = &p.inventory;
    let mut cfg = cfg.group;
    let mut out = Vec::new();
    let dts_ids: HashSet<&str> = inv
        .entries
        .iter()
        .filter(|e| e.kind == "dts.constant")
        .map(|e| e.id.as_str())
        .collect();
    let with_dts = |js_suffix: &str| -> Vec<String> {
        let mut ids = vec![format!("const:{js_suffix}")];
        let dts = format!("dts:constants:{js_suffix}");
        if dts_ids.contains(dts.as_str()) && !excluded.contains(&dts) {
            ids.push(dts);
        }
        ids
    };
    for g in inv.entries.iter().filter(|e| e.kind == "const.group") {
        let name = g.str("name").ok_or("const.group without name")?.to_string();
        let gc = cfg
            .remove(&name)
            .ok_or_else(|| format!("parity/constants.toml has no [group.{name}]"))?;
        let mut items = Vec::new();
        let prefix = format!("const:{name}.");
        let elem_prefix = format!("const:{name}[");
        for e in &inv.entries {
            if excluded.contains(&e.id) {
                continue;
            }
            let item_name = if e.kind == "const.value" {
                e.id.strip_prefix(&prefix).map(str::to_string)
            } else if e.kind == "const.element" && e.id.starts_with(&elem_prefix) {
                e.fields.get("value").and_then(Value::as_str).map(str::to_string)
            } else if e.kind == "const.late_assignment" {
                e.id.strip_prefix(&format!("const-assign:{name}.")).map(str::to_string)
            } else {
                None
            };
            let Some(item_name) = item_name else { continue };
            let value = e
                .fields
                .get("value")
                .and_then(ConstValue::from_json)
                .ok_or_else(|| format!("{}: unsupported value", e.id))?;
            let mut ids = if e.kind == "const.value" {
                with_dts(&format!("{name}.{item_name}"))
            } else {
                vec![e.id.clone()]
            };
            if e.kind == "const.late_assignment" {
                let dts = format!("dts:constants:{name}.{item_name}");
                if dts_ids.contains(dts.as_str()) && !excluded.contains(&dts) {
                    ids.push(dts);
                }
            }
            // A value that Constants.js reassigns later (`Intents.all = ...`) is one item.
            if let Some(existing) = items.iter_mut().find(|i: &&mut Item| i.name == item_name) {
                for id in ids {
                    if !existing.ids.contains(&id) {
                        existing.ids.push(id);
                    }
                }
                continue;
            }
            items.push(Item {
                name: item_name,
                value,
                ids,
            });
        }
        let mut group_ids = vec![g.id.clone()];
        let dts = format!("dts:constants:{name}");
        if dts_ids.contains(dts.as_str()) {
            group_ids.push(dts);
        }
        out.push(Group {
            name,
            cfg: gc,
            items,
            group_ids,
        });
    }
    if let Some(extra) = cfg.keys().next() {
        return Err(format!(
            "parity/constants.toml: [group.{extra}] is not a group of Constants.js"
        ));
    }
    let mut scalars = Vec::new();
    for e in inv.entries.iter().filter(|e| e.kind == "const.scalar") {
        let name = e.str("name").ok_or("const.scalar without name")?.to_string();
        let Some(ConstValue::Number(v)) = e.fields.get("value").and_then(ConstValue::from_json) else {
            return Err(format!("{}: scalar is not a number", e.id));
        };
        scalars.push((name.clone(), v, with_dts(&name)));
    }
    Ok((out, scalars))
}

fn variant_name(g: &Group, item_name: &str) -> String {
    g.cfg
        .rename
        .get(item_name)
        .cloned()
        .unwrap_or_else(|| upper_camel(item_name))
}

/// Generates the files.
pub fn generate(root: &Path, p: &Parity, excluded: &HashSet<String>) -> Result<Vec<GenFile>, String> {
    let cfg_text = std::fs::read_to_string(root.join("parity/constants.toml"))
        .map_err(|e| format!("parity/constants.toml: {e}"))?;
    let cfg: ConstantsConfig = toml::from_str(&cfg_text).map_err(|e| format!("parity/constants.toml: {e}"))?;
    let (groups, scalars) = groups(p, excluded, cfg)?;

    let mut src = String::new();
    let mut test = String::new();
    let mut status = String::new();
    src.push_str("//! Every group of Eris's `lib/Constants.js`, generated by `cargo xtask gen` from\n");
    src.push_str("//! `parity/inventory.json` and `parity/constants.toml`. Do not edit by hand.\n//!\n");
    src.push_str("//! Deprecated values that Eris keeps only as aliases are left out (`parity/excluded.toml`); a\n");
    src.push_str("//! value Discord sends that is not listed here is kept as `Unknown`.\n\n");
    src.push_str("#![allow(clippy::unreadable_literal)]\n\n");
    test.push_str("//! Generated by `cargo xtask gen` from `parity/inventory.json`: every value of Eris's\n");
    test.push_str("//! `lib/Constants.js` compared with the Rust constant. Do not edit by hand.\n\n");
    test.push_str("#![allow(clippy::unreadable_literal)]\n\nuse eris_rust::constants::*;\n");
    status.push_str("# Generated by `cargo xtask gen`: status of every constant of lib/Constants.js. Do not edit.\n");

    let mut record = |ids: &[String], rust: &[String], test_name: &str| {
        let q = |v: &[String]| v.iter().map(|s| rust_string(s)).collect::<Vec<_>>().join(", ");
        let _ = write!(
            status,
            "\n[[done]]\nids = [{}]\nrust = [{}]\ntests = [\"constants::{test_name}\"]\n",
            q(ids),
            q(rust)
        );
    };

    for (name, value, ids) in &scalars {
        let _ = writeln!(
            src,
            "/// `{name}` of Eris's `Constants`.\npub const {name}: u64 = {value};\n"
        );
        let tname = snake(name);
        let _ = writeln!(test, "\n#[test]\nfn {tname}() {{\n    assert_eq!({name}, {value});\n}}");
        record(ids, &[format!("constants::{name}")], &tname);
    }

    for g in &groups {
        let tname = snake(&g.name);
        let rust = &g.cfg.rust;
        let mut t = String::new();
        let _ = writeln!(t, "\n#[test]\nfn {tname}() {{");
        let mut group_symbols = vec![format!("constants::{rust}")];
        match g.cfg.form.as_str() {
            "enum" => {
                let mut seen: BTreeMap<u64, String> = BTreeMap::new();
                let mut variants = Vec::new();
                let mut aliases = Vec::new();
                for it in &g.items {
                    let ConstValue::Number(v) = it.value else {
                        return Err(format!("{}.{}: not a number", g.name, it.name));
                    };
                    let var = variant_name(g, &it.name);
                    if var == "Unknown" {
                        return Err(format!(
                            "{}.{}: rename it in parity/constants.toml (Unknown is the catch-all variant)",
                            g.name, it.name
                        ));
                    }
                    match seen.get(&v) {
                        Some(target) => aliases.push((it, var, target.clone(), v)),
                        None => {
                            seen.insert(v, var.clone());
                            variants.push((it, var, v));
                        }
                    }
                }
                let _ = writeln!(
                    src,
                    "/// `{}` of Eris's `Constants`.\n#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\npub enum {rust} {{",
                    g.name
                );
                for (it, var, v) in &variants {
                    let _ = writeln!(src, "    /// `{}` (`{v}`).\n    {var},", it.name);
                }
                src.push_str("    /// A value this version of the library does not know, kept as received.\n    Unknown(u64),\n}\n\n");
                if !aliases.is_empty() {
                    let _ = writeln!(src, "impl {rust} {{");
                    for (it, _, target, v) in &aliases {
                        let _ = writeln!(
                            src,
                            "    /// `{}` (`{v}`), same value as [`Self::{target}`].\n    pub const {}: Self = Self::{target};",
                            it.name,
                            screaming(&it.name)
                        );
                    }
                    src.push_str("}\n\n");
                }
                let _ = writeln!(src, "impl_numeric_enum!({rust} = {} {{", rust_string(&g.name));
                for (it, var, v) in &variants {
                    let _ = writeln!(src, "    {var} = {v} => {},", rust_string(&it.name));
                }
                src.push_str("} aliases {\n");
                for (it, _, target, _) in &aliases {
                    let _ = writeln!(src, "    {} => {target},", rust_string(&it.name));
                }
                src.push_str("});\n\n");
                for (it, var, v) in &variants {
                    let _ = writeln!(t, "    assert_eq!({rust}::{var}.value(), {v});");
                    let _ = writeln!(t, "    assert_eq!({rust}::from_value({v}), {rust}::{var});");
                    let _ = writeln!(
                        t,
                        "    assert_eq!({rust}::from_eris_name({}), Some({rust}::{var}));",
                        rust_string(&it.name)
                    );
                    record(&it.ids, &[format!("constants::{rust}::{var}")], &tname);
                }
                for (it, _, target, v) in &aliases {
                    let alias = screaming(&it.name);
                    let _ = writeln!(t, "    assert_eq!({rust}::{alias}.value(), {v});");
                    let _ = writeln!(
                        t,
                        "    assert_eq!({rust}::from_eris_name({}), Some({rust}::{target}));",
                        rust_string(&it.name)
                    );
                    record(&it.ids, &[format!("constants::{rust}::{alias}")], &tname);
                }
                let _ = writeln!(t, "    assert_eq!({rust}::VARIANTS.len(), {});", variants.len());
                let unknown = seen.keys().max().map_or(0, |m| m + 1000);
                let _ = writeln!(
                    t,
                    "    assert_eq!({rust}::from_value({unknown}), {rust}::Unknown({unknown}));"
                );
                let _ = writeln!(t, "    assert_eq!({rust}::ERIS_NAME, {});", rust_string(&g.name));
            }
            "flags" => {
                let ser = g.cfg.serde.as_deref().unwrap_or("number");
                let _ = writeln!(
                    src,
                    "bitflags::bitflags! {{\n    /// `{}` of Eris's `Constants`.\n    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]\n    pub struct {rust}: u64 {{",
                    g.name
                );
                for it in &g.items {
                    let ConstValue::Number(v) = it.value else {
                        return Err(format!("{}.{}: not a number", g.name, it.name));
                    };
                    let _ = writeln!(
                        src,
                        "        /// `{}` (`{v}`).\n        const {} = {v};",
                        it.name,
                        screaming(&it.name)
                    );
                }
                src.push_str("    }\n}\n\n");
                let _ = writeln!(src, "impl_flags!({rust} = {}, {ser} {{", rust_string(&g.name));
                for it in &g.items {
                    let _ = writeln!(src, "    {} => {},", rust_string(&it.name), screaming(&it.name));
                }
                src.push_str("});\n\n");
                for it in &g.items {
                    let ConstValue::Number(v) = it.value else { continue };
                    let flag = screaming(&it.name);
                    let _ = writeln!(t, "    assert_eq!({rust}::{flag}.bits(), {v});");
                    let _ = writeln!(
                        t,
                        "    assert_eq!({rust}::from_eris_name({}), Some({rust}::{flag}));",
                        rust_string(&it.name)
                    );
                    record(&it.ids, &[format!("constants::{rust}::{flag}")], &tname);
                }
                let _ = writeln!(t, "    assert_eq!({rust}::ERIS_NAMES.len(), {});", g.items.len());
                let _ = writeln!(t, "    assert_eq!({rust}::ERIS_NAME, {});", rust_string(&g.name));
            }
            "string_enum" | "array" => {
                let enum_name = if g.cfg.form == "array" {
                    g.cfg.enum_name.clone()
                } else {
                    Some(rust.clone())
                };
                if g.cfg.form == "array" {
                    let _ = writeln!(
                        src,
                        "/// `{}` of Eris's `Constants`.\npub const {rust}: &[&str] = &[",
                        g.name
                    );
                    for it in &g.items {
                        let ConstValue::Str(s) = &it.value else {
                            return Err(format!("{}: not a string", g.name));
                        };
                        let _ = writeln!(src, "    {},", rust_string(s));
                    }
                    src.push_str("];\n\n");
                    let list: Vec<String> = g
                        .items
                        .iter()
                        .filter_map(|it| {
                            if let ConstValue::Str(s) = &it.value {
                                Some(rust_string(s))
                            } else {
                                None
                            }
                        })
                        .collect();
                    let _ = writeln!(t, "    assert_eq!({rust}, &[{}]);", list.join(", "));
                }
                if let Some(en) = &enum_name {
                    if g.cfg.form == "array" {
                        group_symbols.push(format!("constants::{en}"));
                    }
                    let doc = if g.cfg.form == "array" {
                        format!("The values of `{}` of Eris's `Constants`, as an enum.", g.name)
                    } else {
                        format!("`{}` of Eris's `Constants`.", g.name)
                    };
                    let _ = writeln!(
                        src,
                        "/// {doc}\n#[derive(Debug, Clone, PartialEq, Eq, Hash)]\npub enum {en} {{"
                    );
                    let mut rows = Vec::new();
                    for it in &g.items {
                        let ConstValue::Str(s) = &it.value else {
                            return Err(format!("{}.{}: not a string", g.name, it.name));
                        };
                        let var = variant_name(g, &it.name);
                        if var == "Unknown" {
                            return Err(format!("{}.{}: rename it in parity/constants.toml", g.name, it.name));
                        }
                        let _ = writeln!(src, "    /// `{}` (`{s:?}`).\n    {var},", it.name);
                        rows.push((it, var, s.clone()));
                    }
                    src.push_str("    /// A value this version of the library does not know, kept as received.\n    Unknown(String),\n}\n\n");
                    let _ = writeln!(src, "impl_string_enum!({en} = {} {{", rust_string(&g.name));
                    for (it, var, s) in &rows {
                        let _ = writeln!(src, "    {var} = {} => {},", rust_string(s), rust_string(&it.name));
                    }
                    src.push_str("});\n\n");
                    for (it, var, s) in &rows {
                        let _ = writeln!(t, "    assert_eq!({en}::{var}.as_str(), {});", rust_string(s));
                        let _ = writeln!(t, "    assert_eq!({en}::from_value({}), {en}::{var});", rust_string(s));
                        let _ = writeln!(
                            t,
                            "    assert_eq!({en}::from_eris_name({}), Some({en}::{var}));",
                            rust_string(&it.name)
                        );
                        let mut rust_syms = vec![format!("constants::{en}::{var}")];
                        if g.cfg.form == "array" {
                            rust_syms.insert(0, format!("constants::{rust}"));
                        }
                        record(&it.ids, &rust_syms, &tname);
                    }
                    let _ = writeln!(
                        t,
                        "    assert_eq!({en}::from_value(\"not-a-known-value\"), {en}::Unknown(\"not-a-known-value\".into()));"
                    );
                } else {
                    for it in &g.items {
                        record(&it.ids, &[format!("constants::{rust}")], &tname);
                    }
                }
            }
            "consts" => {
                let _ = writeln!(
                    src,
                    "/// `{}` of Eris's `Constants`.\n#[derive(Debug, Clone, Copy, PartialEq, Eq)]\npub struct {rust};\n\nimpl {rust} {{",
                    g.name
                );
                for it in &g.items {
                    let ConstValue::Number(v) = it.value else {
                        return Err(format!("{}.{}: not a number", g.name, it.name));
                    };
                    let c = screaming(&it.name);
                    let _ = writeln!(src, "    /// `{}` (`{v}`).\n    pub const {c}: u64 = {v};", it.name);
                    let _ = writeln!(t, "    assert_eq!({rust}::{c}, {v});");
                    record(&it.ids, &[format!("constants::{rust}::{c}")], &tname);
                }
                src.push_str("}\n\n");
            }
            other => return Err(format!("{}: unknown form {other}", g.name)),
        }
        t.push_str("}\n");
        test.push_str(&t);
        record(&g.group_ids, &group_symbols, &tname);
    }

    let endpoints = endpoints(p)?;

    Ok(vec![
        GenFile {
            path: "src/constants.rs",
            content: rustfmt(root, &src)?,
        },
        GenFile {
            path: "src/rest/endpoints.rs",
            content: rustfmt(root, &endpoints)?,
        },
        GenFile {
            path: "tests/constants.rs",
            content: rustfmt(root, &test)?,
        },
        GenFile {
            path: "parity/status/constants.toml",
            content: status,
        },
    ])
}

/// A Rust identifier for a parameter name (a keyword gets a trailing underscore).
fn param_ident(name: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "type", "match", "ref", "self", "move", "use", "mod", "fn", "impl", "loop", "where",
    ];
    let s = snake(name);
    if KEYWORDS.contains(&s.as_str()) {
        format!("{s}_")
    } else {
        s
    }
}

/// `src/rest/endpoints.rs`: every path of Eris's `lib/rest/Endpoints.js`, as constants (no
/// parameter) and functions (parameters in the template's order). The status of each endpoint
/// comes from its request test, not from this file.
fn endpoints(p: &Parity) -> Result<String, String> {
    let mut out = String::new();
    out.push_str(
        "//! Every path of Eris's `lib/rest/Endpoints.js`, generated by `cargo xtask gen` from
",
    );
    out.push_str(
        "//! `parity/inventory.json`. Do not edit by hand.
//!
",
    );
    out.push_str(
        "//! REST paths are relative to [`BASE_URL`], CDN paths to [`CDN_URL`] and client paths to
",
    );
    out.push_str(
        "//! [`CLIENT_URL`]. Each argument of a REST or client path is one path segment: `/`, `\\`, `?` and `#` in it are
//! percent-encoded. An argument that is `.` or `..` is sent as `%252E` or `%252E%252E`, and one
//! whose percent-encoded form decodes to a dot segment has its `%` sent as `%25`: URL parsers
//! read `%2E` itself as a dot, so only a doubly encoded dot stays data once a server or proxy
//! normalizes the path. No argument can lead the request to another endpoint (Eris
//! inserts arguments as given), apart from an empty one, which leaves its segment empty as in
//! Eris (`.../reactions/`). Encoded reserved characters such as `%2F` stay as they are: they
//! are data for Discord, and arguments encoded on purpose (reactions, identities) rely on them.
//! CDN paths take Discord's asset hashes and paths as given, except [`achievement_icon`], whose
//! arguments are segments; [`message_link`] takes its typed ids as given.

",
    );
    out.push_str(
        "use std::fmt::Display;

/// An argument as one path segment.
fn segment(value: impl Display) -> String {
    let s = value.to_string();
    if s == \".\" || s == \"..\" {
        return s.replace('.', \"%252E\");
    }
    let escape_percent = s.contains('%') && decodes_to_dot_segment(&s);
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '/' => out.push_str(\"%2F\"),
            '\\\\' => out.push_str(\"%5C\"),
            '?' => out.push_str(\"%3F\"),
            '#' => out.push_str(\"%23\"),
            '%' if escape_percent => out.push_str(\"%25\"),
            c => out.push(c),
        }
    }
    out
}

/// Whether decoding the percent-encoded characters of an argument once or twice gives `.` or
/// `..`, which a server or proxy normalizing the path would treat as a dot segment.
fn decodes_to_dot_segment(s: &str) -> bool {
    let mut current = s.to_string();
    for _ in 0..2 {
        match crate::util::uri::decode_uri_component(&current) {
            Some(decoded) if decoded == \".\" || decoded == \"..\" => return true,
            Some(decoded) if decoded != current => current = decoded,
            _ => return false,
        }
    }
    false
}

",
    );
    for e in p.inventory.entries.iter().filter(|e| e.kind == "endpoint") {
        let name = e.str("name").ok_or("endpoint without name")?;
        let template = e.str("template").ok_or_else(|| format!("{name}: no template"))?;
        let params: Vec<String> = e
            .fields
            .get("params")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        let doc = format!("`{name}`: `{template}`.");
        // CDN paths take asset paths from Discord (nameplates have slashes), inserted as given.
        let cdn = e.fields.get("cdn").and_then(Value::as_bool).unwrap_or(false);
        if params.is_empty() {
            let _ = writeln!(
                out,
                "/// {doc}
pub const {name}: &str = {};
",
                rust_string(template)
            );
            continue;
        }
        let args: Vec<String> = params
            .iter()
            .map(|p| format!("{}: impl Display", param_ident(p)))
            .collect();
        let mut body = String::new();
        let mut used: Vec<String> = Vec::new();
        let mut rest = template;
        while let Some(start) = rest.find('{') {
            let end = rest[start..]
                .find('}')
                .ok_or_else(|| format!("{name}: unbalanced template"))?
                + start;
            body.push_str(&rest[..start].replace('{', "{{").replace('}', "}}"));
            let param = &rest[start + 1..end];
            if !params.iter().any(|p| p == param) {
                return Err(format!("{name}: template names {param}, which is not a parameter"));
            }
            body.push_str("{}");
            if cdn {
                used.push(param_ident(param));
            } else {
                used.push(format!("segment({})", param_ident(param)));
            }
            rest = &rest[end + 1..];
        }
        body.push_str(&rest.replace('{', "{{").replace('}', "}}"));
        let _ = writeln!(
            out,
            "/// {doc}
pub fn {}({}) -> String {{
    format!({}, {})
}}
",
            snake(name),
            args.join(", "),
            rust_string(&body),
            used.join(", ")
        );
    }
    Ok(out)
}

/// Writes the generated files, or with `check` reports those that differ from the generator.
pub fn run(root: &Path, p: &Parity, excluded: &HashSet<String>, check: bool) -> Result<Vec<String>, String> {
    let files = generate(root, p, excluded)?;
    let mut stale = Vec::new();
    for f in files {
        let path = root.join(f.path);
        let current = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        if current != f.content {
            if check {
                stale.push(format!("{} is out of date (run cargo xtask gen)", f.path));
            } else {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                }
                std::fs::write(&path, &f.content).map_err(|e| format!("{}: {e}", path.display()))?;
                stale.push(format!("wrote {}", f.path));
            }
        }
    }
    Ok(stale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_names() {
        assert_eq!(upper_camel("GUILD_TEXT"), "GuildText");
        assert_eq!(upper_camel("TIER_1"), "Tier1");
        assert_eq!(upper_camel("NSFW"), "Nsfw");
        assert_eq!(upper_camel("jpg"), "Jpg");
        assert_eq!(upper_camel("guild_subscription"), "GuildSubscription");
        assert_eq!(
            upper_camel("APPLICATION_COMMAND_PERMISSIONS_V2"),
            "ApplicationCommandPermissionsV2"
        );
        assert_eq!(screaming("guildMembers"), "GUILD_MEMBERS");
        assert_eq!(screaming("sendTTSMessages"), "SEND_TTS_MESSAGES");
        assert_eq!(screaming("useVAD"), "USE_VAD");
        assert_eq!(screaming("allNonPrivileged"), "ALL_NON_PRIVILEGED");
        assert_eq!(screaming("CROSSPOSTED"), "CROSSPOSTED");
        assert_eq!(snake("ChannelTypes"), "channel_types");
        assert_eq!(snake("MFALevels"), "mfa_levels");
        assert_eq!(snake("GATEWAY_VERSION"), "gateway_version");
    }
}
