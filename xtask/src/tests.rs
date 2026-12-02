//! Test markers (`// parity: <ref>` above a test function) and test runs.
//!
//! A marker line holds one or more references separated by spaces or commas:
//! - `<function>:<case>`: a registry case; `<function>` is a full inventory id
//!   (`js:lib/structures/Message.js#Message.get:cleanContent`) or the part after `#` when it is
//!   unique (`Message.get:cleanContent`);
//! - `dispatch:<EVENT>`: the deserialization test of a gateway event;
//! - `endpoint:<NAME>`: the request test of an endpoint (or its URL test for CDN paths).
//!
//! The marker applies to the next `fn` declared after it. Tests are run by the command itself:
//! a referenced test counts only when it ran and passed (an ignored or filtered test is absent).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// One test function that carries markers.
#[derive(Debug, Clone)]
pub struct MarkedTest {
    /// Source file, relative to the repository root.
    pub file: String,
    /// Line of the `fn`.
    pub line: usize,
    /// Test binary (`eris_rust` for unit tests, the file stem for `tests/<name>.rs`).
    pub target: String,
    /// Module path inside the target (empty at the top).
    pub module: String,
    /// Function name.
    pub name: String,
    /// Source text of the function.
    pub body: String,
    /// References of its markers.
    pub refs: Vec<String>,
}

impl MarkedTest {
    /// `file:line` for messages.
    pub fn place(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    let mut items: Vec<PathBuf> = read.filter_map(Result::ok).map(|d| d.path()).collect();
    items.sort();
    for p in items {
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// Target and module path of a source file that holds tests.
fn target_of(rel: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = rel.split('/').collect();
    let strip = |s: &str| s.strip_suffix(".rs").unwrap_or(s).to_string();
    match parts.as_slice() {
        ["src", rest @ ..] => {
            let mut mods: Vec<String> = rest.iter().map(|s| strip(s)).collect();
            if mods.last().is_some_and(|m| m == "lib" || m == "mod") {
                mods.pop();
            }
            Some(("eris_rust".to_string(), mods.join("::")))
        }
        ["tests", file] => Some((strip(file), String::new())),
        ["tests", dir, rest @ ..] => {
            let mut mods: Vec<String> = rest.iter().map(|s| strip(s)).collect();
            if mods.last().is_some_and(|m| m == "main" || m == "mod") {
                mods.pop();
            }
            Some(((*dir).to_string(), mods.join("::")))
        }
        _ => None,
    }
}

fn fn_name(line: &str) -> Option<String> {
    let mut words = line.split(|c: char| c.is_whitespace() || c == '(' || c == '<');
    while let Some(w) = words.next() {
        if w == "fn" {
            return words.next().filter(|n| !n.is_empty()).map(str::to_string);
        }
    }
    None
}

/// Source of the function starting at `start` (lines until its braces balance).
fn body_from(lines: &[&str], start: usize) -> String {
    let mut depth = 0i32;
    let mut seen = false;
    let mut out = String::new();
    for line in &lines[start..] {
        out.push_str(line);
        out.push('\n');
        for c in line.chars() {
            match c {
                '{' => {
                    depth += 1;
                    seen = true;
                }
                '}' => depth -= 1,
                _ => {}
            }
        }
        if seen && depth <= 0 {
            break;
        }
    }
    out
}

/// Finds every marked test under `src/` and `tests/`, with the problems met.
pub fn markers(root: &Path) -> (Vec<MarkedTest>, Vec<String>) {
    let mut files = Vec::new();
    rs_files(&root.join("src"), &mut files);
    rs_files(&root.join("tests"), &mut files);
    let mut out = Vec::new();
    let mut problems = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string()
            .replace('\\', "/");
        let Ok(text) = fs::read_to_string(&path) else {
            problems.push(format!("{rel}: unreadable"));
            continue;
        };
        let lines: Vec<&str> = text.lines().collect();
        let mut pending: Vec<String> = Vec::new();
        let mut pending_line = 0;
        for (i, line) in lines.iter().enumerate() {
            let t = line.trim();
            if let Some(rest) = t
                .strip_prefix("//")
                .map(str::trim_start)
                .and_then(|r| r.strip_prefix("parity:"))
            {
                if pending.is_empty() {
                    pending_line = i + 1;
                }
                pending.extend(
                    rest.split([' ', ',', '\t'])
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string),
                );
                continue;
            }
            if pending.is_empty() {
                continue;
            }
            if let Some(name) = fn_name(t) {
                match target_of(&rel) {
                    Some((target, module)) => out.push(MarkedTest {
                        file: rel.clone(),
                        line: i + 1,
                        target,
                        module,
                        name,
                        body: body_from(&lines, i),
                        refs: std::mem::take(&mut pending),
                    }),
                    None => {
                        problems.push(format!("{rel}:{pending_line}: parity marker outside src/ and tests/"));
                        pending.clear();
                    }
                }
            } else if !(t.is_empty() || t.starts_with("#[") || t.starts_with("//") || t.starts_with("///")) {
                problems.push(format!(
                    "{rel}:{pending_line}: parity marker not followed by a function"
                ));
                pending.clear();
            }
        }
        if !pending.is_empty() {
            problems.push(format!("{rel}:{pending_line}: parity marker at the end of the file"));
        }
    }
    (out, problems)
}

/// Outcome of one test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Ran and passed.
    Passed,
    /// Ran and failed.
    Failed,
    /// Ignored.
    Ignored,
}

/// Results of a test run: `<target>::<test path>` -> outcome.
#[derive(Default)]
pub struct Results {
    /// Every test that the binaries reported.
    pub outcomes: BTreeMap<String, Outcome>,
    /// Problems met while building or running.
    pub problems: Vec<String>,
}

impl Results {
    /// The full names (`<target>::<path>`) of a marked test, resolved against the run.
    pub fn resolve(&self, t: &MarkedTest) -> Vec<String> {
        let prefix = format!("{}::", t.target);
        let module = if t.module.is_empty() {
            String::new()
        } else {
            format!("{}::", t.module)
        };
        self.outcomes
            .keys()
            .filter(|full| {
                let Some(path) = full.strip_prefix(&prefix) else {
                    return false;
                };
                let Some(rest) = path.strip_prefix(&module) else {
                    return false;
                };
                rest == t.name || rest.ends_with(&format!("::{}", t.name))
            })
            .cloned()
            .collect()
    }
}

/// Builds the tests of the main package with the given cargo feature arguments and runs every
/// test binary.
pub fn run(root: &Path, feature_args: &[&str]) -> Results {
    let mut results = Results::default();
    let mut build = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string()));
    build
        .current_dir(root)
        .args([
            "test",
            "--package",
            "eris-rust",
            "--no-run",
            "--message-format=json-render-diagnostics",
        ])
        .args(feature_args);
    let output = match build.output() {
        Ok(o) => o,
        Err(e) => {
            results.problems.push(format!("cargo test --no-run: {e}"));
            return results;
        }
    };
    if !output.status.success() {
        results.problems.push(format!(
            "cargo test --no-run {} failed:\n{}",
            feature_args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        ));
        return results;
    }
    let mut binaries: Vec<(String, PathBuf)> = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Ok(msg) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if msg["reason"] != "compiler-artifact" || msg["profile"]["test"] != true {
            continue;
        }
        let (Some(exe), Some(name)) = (msg["executable"].as_str(), msg["target"]["name"].as_str()) else {
            continue;
        };
        binaries.push((name.replace('-', "_"), PathBuf::from(exe)));
    }
    for (target, exe) in binaries {
        let out = Command::new(&exe)
            .current_dir(root)
            .env("CARGO_MANIFEST_DIR", root)
            .args(["--color", "never", "--test-threads", "4"])
            .output();
        let out = match out {
            Ok(o) => o,
            Err(e) => {
                results.problems.push(format!("{}: {e}", exe.display()));
                continue;
            }
        };
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let Some(rest) = line.strip_prefix("test ") else {
                continue;
            };
            let Some((name, status)) = rest.rsplit_once(" ... ") else {
                continue;
            };
            let outcome = match status.trim() {
                "ok" => Outcome::Passed,
                "FAILED" => Outcome::Failed,
                s if s.starts_with("ignored") => Outcome::Ignored,
                _ => continue,
            };
            results.outcomes.insert(format!("{target}::{}", name.trim()), outcome);
        }
    }
    results
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn maps_files_to_test_targets() {
        assert_eq!(target_of("src/lib.rs"), Some(("eris_rust".into(), String::new())));
        assert_eq!(target_of("src/rest/mod.rs"), Some(("eris_rust".into(), "rest".into())));
        assert_eq!(
            target_of("src/rest/bucket.rs"),
            Some(("eris_rust".into(), "rest::bucket".into()))
        );
        assert_eq!(target_of("tests/rest.rs"), Some(("rest".into(), String::new())));
        assert_eq!(
            target_of("tests/gateway/main.rs"),
            Some(("gateway".into(), String::new()))
        );
        assert_eq!(
            target_of("tests/gateway/events.rs"),
            Some(("gateway".into(), "events".into()))
        );
        assert_eq!(target_of("examples/x.rs"), None);
    }

    #[test]
    fn finds_function_names() {
        assert_eq!(fn_name("async fn sends_body() {").as_deref(), Some("sends_body"));
        assert_eq!(fn_name("pub(crate) fn f<T>(x: T)").as_deref(), Some("f"));
        assert_eq!(fn_name("let x = 1;"), None);
    }

    #[test]
    fn reads_markers_and_bodies() {
        let dir = std::env::temp_dir().join(format!("xtask-markers-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("tests")).unwrap();
        let text = [
            "// parity: Client.getMessages:query, endpoint:CHANNEL_MESSAGES",
            "#[tokio::test]",
            "async fn get_messages() {",
            "    let server = MockServer::start();",
            "}",
            "",
            "// parity: dispatch:READY",
            "let stray = 1;",
            "",
        ]
        .join("\n");
        fs::write(dir.join("tests/rest.rs"), text).unwrap();
        let (marked, problems) = markers(&dir);
        assert_eq!(marked.len(), 1);
        let t = &marked[0];
        assert_eq!(
            (t.target.as_str(), t.module.as_str(), t.name.as_str(), t.line),
            ("rest", "", "get_messages", 3)
        );
        assert_eq!(t.refs, ["Client.getMessages:query", "endpoint:CHANNEL_MESSAGES"]);
        assert!(t.body.contains("MockServer") && !t.body.contains("stray"));
        assert_eq!(problems.len(), 1, "{problems:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_marked_tests_against_a_run() {
        let mut r = Results::default();
        r.outcomes
            .insert("eris_rust::rest::bucket::tests::drains".into(), Outcome::Passed);
        r.outcomes
            .insert("eris_rust::rest::tests::drains".into(), Outcome::Passed);
        r.outcomes.insert("rest::get_messages".into(), Outcome::Ignored);
        let t = |target: &str, module: &str, name: &str| MarkedTest {
            file: String::new(),
            line: 1,
            target: target.into(),
            module: module.into(),
            name: name.into(),
            body: String::new(),
            refs: Vec::new(),
        };
        assert_eq!(
            r.resolve(&t("eris_rust", "rest::bucket", "drains")),
            ["eris_rust::rest::bucket::tests::drains"]
        );
        assert_eq!(r.resolve(&t("eris_rust", "rest", "drains")).len(), 2);
        assert_eq!(r.resolve(&t("rest", "", "get_messages")), ["rest::get_messages"]);
        assert!(r.resolve(&t("rest", "", "other")).is_empty());
    }
}
