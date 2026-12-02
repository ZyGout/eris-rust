//! Loading of the parity data: inventory, registry, review statuses, exclusions, statuses and
//! milestones.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value};

/// Function kinds that are nested inside another function (callbacks, timers, handlers).
pub const NESTED_FN_KINDS: &[&str] = &[
    "callback",
    "array_callback",
    "timer",
    "event_handler",
    "nested_function",
    "object_function",
    "object_method",
];

/// One inventory entry: its id, its kind and every other extracted field.
#[derive(Debug, Deserialize)]
pub struct Entry {
    /// Stable id.
    pub id: String,
    /// Entry kind (`js.function`, `dts.field`, ...).
    pub kind: String,
    /// Every other field, as extracted.
    #[serde(flatten)]
    pub fields: Map<String, Value>,
}

impl Entry {
    /// A string field, when present and a string.
    pub fn str(&self, key: &str) -> Option<&str> {
        self.fields.get(key).and_then(Value::as_str)
    }

    /// Whether this entry is a function nested inside another function.
    pub fn is_nested_fn(&self) -> bool {
        self.kind == "js.function" && self.str("fn_kind").is_some_and(|k| NESTED_FN_KINDS.contains(&k))
    }
}

/// One manual-review item of the inventory.
#[derive(Debug, Deserialize)]
pub struct ManualReview {
    /// Stable id.
    pub id: String,
}

#[derive(Deserialize)]
struct InventoryFile {
    entries: Vec<Entry>,
    manual_review: Vec<ManualReview>,
}

/// The inventory with an index by id.
pub struct Inventory {
    /// Every entry, in file order.
    pub entries: Vec<Entry>,
    /// Entry index by id.
    pub by_id: HashMap<String, usize>,
    /// Manual-review items.
    pub manual_review: Vec<ManualReview>,
}

impl Inventory {
    /// The entry with this id.
    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.by_id.get(id).map(|&i| &self.entries[i])
    }

    /// The top-level function that owns this function id (itself when it is not nested).
    pub fn root_fn<'a>(&'a self, id: &'a str) -> &'a str {
        let mut current = id;
        while let Some(entry) = self.get(current) {
            if !entry.is_nested_fn() {
                break;
            }
            match entry.str("parent") {
                Some(parent) => current = parent,
                None => break,
            }
        }
        current
    }
}

/// One function of the behavior registry.
#[derive(Debug, Deserialize)]
pub struct RegFn {
    /// Inventory id of the function.
    pub id: String,
    /// Source lines (`start-end`).
    pub lines: String,
    /// Whether the function was read in full.
    pub read: bool,
    /// One-line summary.
    pub summary: String,
    /// Edge cases, one per key.
    #[serde(default)]
    pub cases: BTreeMap<String, String>,
    /// Descriptions of the nested functions, keyed by their id suffix.
    #[serde(default)]
    pub nested: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct RegistryFile {
    source: String,
    #[serde(default, rename = "fn")]
    fns: Vec<RegFn>,
}

/// The behavior registry, indexed by function id.
pub struct Registry {
    /// Functions by id.
    pub fns: BTreeMap<String, RegFn>,
    /// Registry file of each function, for messages.
    pub file_of: HashMap<String, PathBuf>,
    /// Source file of each registry file.
    pub sources: Vec<(PathBuf, String)>,
}

/// A manual-review status.
#[derive(Debug, Deserialize)]
pub struct ReviewStatus {
    /// Manual-review item id.
    pub id: String,
    /// Status (only `covered` is accepted).
    pub status: String,
    /// Registry function whose cases specify the item.
    pub registry: String,
    /// Those cases.
    pub cases: Vec<String>,
}

#[derive(Deserialize)]
struct ReviewFile {
    item: Vec<ReviewStatus>,
}

/// An excluded inventory entry.
#[derive(Debug, Deserialize)]
pub struct ExcludedEntry {
    /// Inventory id.
    pub id: String,
    /// Category: deprecated, browser or etf.
    pub category: String,
    /// Why.
    pub reason: String,
}

/// An excluded registry case.
#[derive(Debug, Deserialize)]
pub struct ExcludedCase {
    /// Registry function id.
    pub registry: String,
    /// Case key.
    pub case: String,
    /// Category: deprecated, browser or etf.
    pub category: String,
    /// Why.
    pub reason: String,
}

/// An entry flagged deprecated by the extractor but ported, with one behavior excluded.
#[derive(Debug, Deserialize)]
pub struct KeptEntry {
    /// Inventory id.
    pub id: String,
    /// Registry cases (`<function id>:<case>`) that hold the excluded behavior.
    pub cases: Vec<String>,
}

/// The exclusions.
#[derive(Debug, Deserialize)]
pub struct Excluded {
    /// Excluded entries.
    #[serde(default)]
    pub entry: Vec<ExcludedEntry>,
    /// Excluded registry cases.
    #[serde(default)]
    pub case: Vec<ExcludedCase>,
    /// Entries flagged deprecated but kept.
    #[serde(default)]
    pub kept: Vec<KeptEntry>,
}

/// One `done` record of a status file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoneRecord {
    /// Inventory ids finished by this record.
    pub ids: Vec<String>,
    /// Rust symbols that implement them (paths from the crate root, `crate::` optional).
    #[serde(default)]
    pub rust: Vec<String>,
    /// Tests that prove them (`<test target>::<test path>`).
    #[serde(default)]
    pub tests: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusFile {
    #[serde(default)]
    done: Vec<DoneRecord>,
}

/// One milestone.
#[derive(Debug, Deserialize)]
pub struct Milestone {
    /// Id (`m1`...).
    pub id: String,
    /// Title.
    pub title: String,
}

/// One anchor rule.
#[derive(Debug, Deserialize)]
pub struct AnchorRule {
    /// Milestone given by the rule.
    pub milestone: String,
    /// Regex on the anchor.
    pub anchor: String,
}

/// One registry case rule.
#[derive(Debug, Deserialize)]
pub struct CaseRule {
    /// Milestone given by the rule.
    pub milestone: String,
    /// Regex on `<function id>:<case>`.
    pub case: String,
}

/// The milestone file.
#[derive(Debug, Deserialize)]
pub struct MilestoneFile {
    /// Last finished milestone (`m0` before the first one).
    pub current: String,
    /// Milestones in order.
    pub milestone: Vec<Milestone>,
    /// Anchor rules, first match wins.
    #[serde(default)]
    pub rule: Vec<AnchorRule>,
    /// Case rules, first match wins.
    #[serde(default)]
    pub case_rule: Vec<CaseRule>,
    /// Entry rules, tried before the anchor rules: first match wins.
    #[serde(default)]
    pub entry_rule: Vec<EntryRule>,
}

/// A rule on the id of an inventory entry, for the few entries whose anchor (shared with their
/// class) does not tell their milestone.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryRule {
    /// Milestone given by the rule.
    pub milestone: String,
    /// Regex on the entry id.
    pub id: String,
}

/// Everything under `parity/`.
pub struct Parity {
    /// Inventory.
    pub inventory: Inventory,
    /// Behavior registry.
    pub registry: Registry,
    /// Manual-review statuses.
    pub review: Vec<ReviewStatus>,
    /// Exclusions.
    pub excluded: Excluded,
    /// Status records with the file they come from.
    pub done: Vec<(PathBuf, DoneRecord)>,
    /// Milestones and their rules.
    pub milestones: MilestoneFile,
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn toml_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    let mut items: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|d| d.path())
        .collect();
    items.sort();
    for path in items {
        if path.is_dir() {
            toml_files(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "toml") {
            out.push(path);
        }
    }
    Ok(())
}

impl Parity {
    /// Loads `parity/` under the repository root.
    pub fn load(root: &Path) -> Result<Self, String> {
        let dir = root.join("parity");

        let inv: InventoryFile =
            serde_json::from_str(&read(&dir.join("inventory.json"))?).map_err(|e| format!("inventory.json: {e}"))?;
        let by_id = inv.entries.iter().enumerate().map(|(i, e)| (e.id.clone(), i)).collect();
        let inventory = Inventory {
            entries: inv.entries,
            by_id,
            manual_review: inv.manual_review,
        };

        let mut files = Vec::new();
        toml_files(&dir.join("registry"), &mut files)?;
        let mut registry = Registry {
            fns: BTreeMap::new(),
            file_of: HashMap::new(),
            sources: Vec::new(),
        };
        for path in files {
            let file: RegistryFile = toml::from_str(&read(&path)?).map_err(|e| format!("{}: {e}", path.display()))?;
            registry.sources.push((path.clone(), file.source));
            for f in file.fns {
                if registry.fns.contains_key(&f.id) {
                    return Err(format!("{}: function {} listed twice", path.display(), f.id));
                }
                registry.file_of.insert(f.id.clone(), path.clone());
                registry.fns.insert(f.id.clone(), f);
            }
        }

        let review: ReviewFile =
            toml::from_str(&read(&dir.join("review.toml"))?).map_err(|e| format!("review.toml: {e}"))?;
        let excluded: Excluded =
            toml::from_str(&read(&dir.join("excluded.toml"))?).map_err(|e| format!("excluded.toml: {e}"))?;

        let mut files = Vec::new();
        toml_files(&dir.join("status"), &mut files)?;
        let mut done = Vec::new();
        for path in files {
            let file: StatusFile = toml::from_str(&read(&path)?).map_err(|e| format!("{}: {e}", path.display()))?;
            done.extend(file.done.into_iter().map(|d| (path.clone(), d)));
        }

        let milestones: MilestoneFile =
            toml::from_str(&read(&dir.join("milestones.toml"))?).map_err(|e| format!("milestones.toml: {e}"))?;

        Ok(Self {
            inventory,
            registry,
            review: review.item,
            excluded,
            done,
            milestones,
        })
    }
}
