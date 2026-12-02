//! Development tasks for eris-rust.
//!
//! `cargo xtask parity [--scope <milestone|current|all>] [--no-run] [--verbose]` checks the port
//! against the Eris inventory (see `PLAN.md`, section 10).

mod codegen;
mod consistency;
mod data;
mod milestones;
mod scan;
mod symbols;
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use data::Parity;
use milestones::Ms;
use tests::Outcome;

const USAGE: &str = "usage: cargo xtask gen [--check] | cargo xtask symbols | cargo xtask parity [--scope <m1..m6|current|all>] [--no-run] [--verbose] [--anchors]";

/// Kinds whose `done` record may name no test: their Rust symbol is the evidence (functions
/// are proven by their registry cases, which are checked one by one).
const SYMBOL_ONLY_KINDS: &[&str] = &[
    "js.function",
    "js.class",
    "js.require",
    "js.module_export",
    "export.cjs",
    "export.esm",
    "dts.import",
    "dts.export",
    "dts.class",
    "dts.interface",
    "dts.type",
    "dts.event_interface",
    "dts.const",
    "dts.function",
    "const.group",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("parity") => parity(&args[1..]),
        Some("gen") => generate(&args[1..]),
        Some("symbols") if args.len() == 1 => {
            // Tooling aid: every path of the symbol index, sorted.
            let s = symbols::index(&root());
            let mut paths: Vec<&String> = s.paths.iter().collect();
            paths.sort();
            for p in paths {
                println!("{p}");
            }
            for p in &s.problems {
                eprintln!("{p}");
            }
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn generate(args: &[String]) -> ExitCode {
    let check = match args {
        [] => false,
        [a] if a == "--check" => true,
        _ => {
            eprintln!("usage: cargo xtask gen [--check]");
            return ExitCode::from(2);
        }
    };
    let root = root();
    let p = match Parity::load(&root) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("gen: {e}");
            return ExitCode::from(2);
        }
    };
    // Only the exclusion sets are needed here; `cargo xtask parity` reports the data problems
    // (including those of the status file this command rewrites).
    let (_, excl) = consistency::check(&root, &p);
    match codegen::run(&root, &p, &excl.entries, check) {
        Ok(lines) => {
            for l in &lines {
                println!("{l}");
            }
            if check && !lines.is_empty() {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            eprintln!("gen: {e}");
            ExitCode::from(2)
        }
    }
}

/// A named list of problems.
struct Category {
    name: &'static str,
    items: Vec<String>,
}

fn print_category(c: &Category, verbose: bool) {
    println!("  {:<34} {}", c.name, c.items.len());
    let shown = if verbose { c.items.len() } else { c.items.len().min(15) };
    for item in &c.items[..shown] {
        println!("      {item}");
    }
    if shown < c.items.len() {
        println!("      ... {} more (--verbose lists them all)", c.items.len() - shown);
    }
}

/// Which registry case, gateway event or endpoint a marker reference designates.
enum Target {
    Case(String, String),
    Dispatch(String),
    Endpoint(String),
}

fn resolve_ref(r: &str, p: &Parity, short_fns: &HashMap<&str, Vec<&str>>) -> Result<Target, String> {
    if let Some(name) = r.strip_prefix("dispatch:") {
        let id = format!("dispatch:{name}");
        return if p.inventory.get(&id).is_some() {
            Ok(Target::Dispatch(id))
        } else {
            Err(format!("unknown gateway event {name}"))
        };
    }
    if let Some(name) = r.strip_prefix("endpoint:") {
        let id = format!("endpoint:{name}");
        return if p.inventory.get(&id).is_some() {
            Ok(Target::Endpoint(id))
        } else {
            Err(format!("unknown endpoint {name}"))
        };
    }
    let (f, case) = consistency::split_case(r).ok_or_else(|| format!("{r} is not <function>:<case>"))?;
    let fid = if f.contains('#') {
        f.to_string()
    } else {
        match short_fns.get(f).map(Vec::as_slice) {
            Some([one]) => (*one).to_string(),
            Some(many) if many.len() > 1 => return Err(format!("{f} is ambiguous, use the full id")),
            _ => return Err(format!("unknown registry function {f}")),
        }
    };
    match p.registry.fns.get(&fid) {
        Some(func) if func.cases.contains_key(case) => Ok(Target::Case(fid, case.to_string())),
        Some(_) => Err(format!("{fid} has no case {case}")),
        None => Err(format!("unknown registry function {fid}")),
    }
}

/// Whether a test body sends requests to the mock server: it names `MockServer` or calls the
/// `mock()` helper that starts one.
fn uses_mock_server(body: &str) -> bool {
    body.contains("MockServer") || body.contains("mock().await")
}

/// Whether the endpoint only builds a URL (CDN paths, client URLs, endpoints no Eris function
/// calls): its test checks the exact URL instead of a request (PLAN.md, section 12).
fn url_only_endpoint(p: &Parity, id: &str, called: &HashSet<String>) -> bool {
    let Some(e) = p.inventory.get(id) else { return false };
    let flag = |k: &str| e.fields.get(k).and_then(serde_json::Value::as_bool).unwrap_or(false);
    let name = id.strip_prefix("endpoint:").unwrap_or(id);
    flag("cdn") || flag("client_url") || !called.contains(name)
}

fn parity(args: &[String]) -> ExitCode {
    let mut scope_arg = "current".to_string();
    let mut run_tests = true;
    let mut verbose = false;
    let mut anchors = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--scope" => match it.next() {
                Some(s) => scope_arg = s.clone(),
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            },
            "--no-run" => run_tests = false,
            "--verbose" => verbose = true,
            "--anchors" => anchors = true,
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }

    let root = root();
    let p = match Parity::load(&root) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("parity: {e}");
            return ExitCode::from(2);
        }
    };
    let assign = match milestones::assign(&p) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("parity: {e}");
            return ExitCode::from(2);
        }
    };
    let scope: Ms = match assign.parse_scope(&scope_arg) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("parity: {e}");
            return ExitCode::from(2);
        }
    };

    if anchors {
        // Review aid: how many entries each anchor sends to each milestone.
        let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
        for (i, a) in assign.anchor.iter().enumerate() {
            let ms = assign.entry[i].map_or("none".to_string(), |m| assign.name(m).to_string());
            *counts.entry((ms, a.clone())).or_default() += 1;
        }
        for ((ms, a), c) in counts {
            println!("{ms}	{c}	{a}");
        }
        return ExitCode::SUCCESS;
    }

    let (data_problems, excl) = consistency::check(&root, &p);
    let symbols = symbols::index(&root);
    let (marked, marker_problems) = tests::markers(&root);
    let results = if run_tests {
        tests::run(&root, &["--all-features"])
    } else {
        tests::Results::default()
    };
    let placeholders = scan::scan(&root);
    let stale = codegen::run(&root, &p, &excl.entries, true).unwrap_or_else(|e| vec![e]);

    let inv = &p.inventory;

    // Unassigned entries and cases.
    let mut unassigned = Vec::new();
    for (i, e) in inv.entries.iter().enumerate() {
        if assign.entry[i].is_none() && !excl.entries.contains(&e.id) {
            unassigned.push(format!("{} (anchor {})", e.id, assign.anchor[i]));
        }
    }
    for ((f, c), ms) in &assign.case {
        if ms.is_none() && !excl.cases.contains(&(f.clone(), c.clone())) {
            unassigned.push(format!("case {f}:{c}"));
        }
    }
    unassigned.sort();

    // Marker resolution.
    let mut short_fns: HashMap<&str, Vec<&str>> = HashMap::new();
    for fid in p.registry.fns.keys() {
        if let Some((_, short)) = fid.split_once('#') {
            short_fns.entry(short).or_default().push(fid.as_str());
        }
    }
    let mut marker_items: Vec<String> = marker_problems;
    let mut case_tests: HashMap<(String, String), Vec<usize>> = HashMap::new();
    let mut dispatch_tests: HashMap<String, Vec<usize>> = HashMap::new();
    let mut endpoint_tests: HashMap<String, Vec<usize>> = HashMap::new();
    let mut test_passed: HashMap<usize, bool> = HashMap::new();
    for (idx, t) in marked.iter().enumerate() {
        if run_tests {
            let names = results.resolve(t);
            match names.as_slice() {
                [one] => {
                    test_passed.insert(idx, results.outcomes.get(one) == Some(&Outcome::Passed));
                }
                [] => marker_items.push(format!(
                    "{}: test {} did not run (missing #[test], filtered or not compiled)",
                    t.place(),
                    t.name
                )),
                many => marker_items.push(format!(
                    "{}: test {} matches several tests: {}",
                    t.place(),
                    t.name,
                    many.join(", ")
                )),
            }
        }
        for r in &t.refs {
            match resolve_ref(r, &p, &short_fns) {
                Ok(Target::Case(f, c)) => case_tests.entry((f, c)).or_default().push(idx),
                Ok(Target::Dispatch(id)) => dispatch_tests.entry(id).or_default().push(idx),
                Ok(Target::Endpoint(id)) => endpoint_tests.entry(id).or_default().push(idx),
                Err(e) => marker_items.push(format!("{}: marker {r}: {e}", t.place())),
            }
        }
    }
    let passed = |i: &usize| -> bool { test_passed.get(i).copied().unwrap_or(false) };

    // Done records: symbols and tests.
    let mut done: HashSet<&str> = HashSet::new();
    let mut bad_symbols = Vec::new();
    let mut bad_tests = Vec::new();
    for (path, d) in &p.done {
        let file = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .display()
            .to_string()
            .replace('\\', "/");
        let first = d.ids.first().map_or("?", String::as_str);
        for s in &d.rust {
            if !symbols.contains(s) {
                bad_symbols.push(format!("{file}: {first}: Rust symbol {s} does not exist"));
            }
        }
        let needs_tests = d.ids.iter().any(|id| {
            inv.get(id)
                .is_some_and(|e| !SYMBOL_ONLY_KINDS.contains(&e.kind.as_str()))
        });
        if needs_tests && d.tests.is_empty() {
            bad_tests.push(format!("{file}: {first}: no test named"));
        }
        for t in &d.tests {
            if !run_tests {
                bad_tests.push(format!("{file}: {first}: test {t} not run (--no-run)"));
                continue;
            }
            match results.outcomes.get(t) {
                Some(Outcome::Passed) => {}
                Some(Outcome::Failed) => bad_tests.push(format!("{file}: {first}: test {t} failed")),
                Some(Outcome::Ignored) => bad_tests.push(format!("{file}: {first}: test {t} is ignored")),
                None => bad_tests.push(format!("{file}: {first}: test {t} does not exist or did not run")),
            }
        }
        done.extend(d.ids.iter().map(String::as_str));
    }

    // Per-milestone coverage.
    let called: HashSet<String> = inv
        .entries
        .iter()
        .filter(|e| e.kind == "js.rest_call")
        .filter_map(|e| e.str("endpoint").map(str::to_string))
        .collect();
    let n = assign.names.len();
    let mut no_status: BTreeMap<Ms, Vec<String>> = BTreeMap::new();
    let mut untested_cases: BTreeMap<Ms, Vec<String>> = BTreeMap::new();
    let mut untested_dispatch: BTreeMap<Ms, Vec<String>> = BTreeMap::new();
    let mut untested_endpoints: BTreeMap<Ms, Vec<String>> = BTreeMap::new();
    for (i, e) in inv.entries.iter().enumerate() {
        if excl.entries.contains(&e.id) {
            continue;
        }
        let Some(ms) = assign.entry[i] else { continue };
        if !done.contains(e.id.as_str()) {
            no_status.entry(ms).or_default().push(e.id.clone());
        }
        if e.kind == "dispatch" && !dispatch_tests.get(&e.id).is_some_and(|ts| ts.iter().any(passed)) {
            untested_dispatch.entry(ms).or_default().push(e.id.clone());
        }
        if e.kind == "endpoint" {
            let url_only = url_only_endpoint(&p, &e.id, &called);
            let ok = endpoint_tests.get(&e.id).is_some_and(|ts| {
                ts.iter()
                    .any(|i| passed(i) && (url_only || uses_mock_server(&marked[*i].body)))
            });
            if !ok {
                let how = if url_only {
                    "URL test"
                } else {
                    "mock-server request test"
                };
                untested_endpoints
                    .entry(ms)
                    .or_default()
                    .push(format!("{} (needs a {how})", e.id));
            }
        }
    }
    for ((f, c), ms) in &assign.case {
        if excl.cases.contains(&(f.clone(), c.clone())) {
            continue;
        }
        let Some(ms) = *ms else { continue };
        if !case_tests
            .get(&(f.clone(), c.clone()))
            .is_some_and(|ts| ts.iter().any(passed))
        {
            untested_cases.entry(ms).or_default().push(format!("{f}:{c}"));
        }
    }
    let in_scope = |m: &BTreeMap<Ms, Vec<String>>| -> Vec<String> {
        let mut v: Vec<String> = m
            .iter()
            .filter(|(ms, _)| **ms <= scope)
            .flat_map(|(_, items)| items.iter().cloned())
            .collect();
        v.sort();
        v
    };

    let failing: Vec<String> = results
        .outcomes
        .iter()
        .filter(|(_, o)| **o == Outcome::Failed)
        .map(|(k, _)| k.clone())
        .collect();
    let mut run_problems = results.problems.clone();
    if !run_tests {
        run_problems.push("tests were not run (--no-run): the result is incomplete".to_string());
    }
    let mut symbol_problems = symbols.problems.clone();
    symbol_problems.extend(bad_symbols);

    let categories = vec![
        Category {
            name: "parity data inconsistencies",
            items: data_problems,
        },
        Category {
            name: "unassigned to a milestone",
            items: unassigned,
        },
        Category {
            name: "test build or run problems",
            items: run_problems,
        },
        Category {
            name: "failing tests",
            items: failing,
        },
        Category {
            name: "bad parity markers",
            items: marker_items,
        },
        Category {
            name: "missing Rust symbols",
            items: symbol_problems,
        },
        Category {
            name: "done entries without passing tests",
            items: bad_tests,
        },
        Category {
            name: "placeholders in the code",
            items: placeholders,
        },
        Category {
            name: "generated files out of date",
            items: stale,
        },
        Category {
            name: "entries without status",
            items: in_scope(&no_status),
        },
        Category {
            name: "edge cases without passing test",
            items: in_scope(&untested_cases),
        },
        Category {
            name: "gateway events without test",
            items: in_scope(&untested_dispatch),
        },
        Category {
            name: "endpoints without test",
            items: in_scope(&untested_endpoints),
        },
    ];

    let scope_name = if scope == 0 {
        "m0 (no milestone finished)".to_string()
    } else {
        format!("{} ({})", assign.name(scope), assign.titles[scope - 1])
    };
    println!("cargo xtask parity: scope {scope_name}");
    println!(
        "inventory {} entries ({} excluded), registry {} functions and {} cases ({} excluded), {} marked tests, {} tests run",
        inv.entries.len(),
        excl.entries.len(),
        p.registry.fns.len(),
        assign.case.len(),
        excl.cases.len(),
        marked.len(),
        results.outcomes.len()
    );
    println!();
    println!("checks (in scope, or global):");
    let mut total = 0;
    for c in &categories {
        print_category(c, verbose);
        total += c.items.len();
    }

    println!();
    println!("remaining by milestone (all milestones):");
    println!(
        "  {:<6} {:<30} {:>9} {:>7} {:>9} {:>10}",
        "", "", "entries", "cases", "events", "endpoints"
    );
    let count = |m: &BTreeMap<Ms, Vec<String>>, ms: Ms| m.get(&ms).map_or(0, Vec::len);
    let mut sums = [0usize; 4];
    for ms in 1..=n {
        let row = [
            count(&no_status, ms),
            count(&untested_cases, ms),
            count(&untested_dispatch, ms),
            count(&untested_endpoints, ms),
        ];
        for (s, r) in sums.iter_mut().zip(row) {
            *s += r;
        }
        let mark = if ms <= scope { "*" } else { " " };
        println!(
            "  {mark}{:<5} {:<30} {:>9} {:>7} {:>9} {:>10}",
            assign.name(ms),
            assign.titles[ms - 1],
            row[0],
            row[1],
            row[2],
            row[3]
        );
    }
    println!(
        "  {:<6} {:<30} {:>9} {:>7} {:>9} {:>10}",
        "", "total", sums[0], sums[1], sums[2], sums[3]
    );
    println!("  (* = in scope)");
    println!();
    if total == 0 {
        println!("RESULT: OK");
        ExitCode::SUCCESS
    } else {
        println!("RESULT: FAILED ({total} problems in scope)");
        ExitCode::FAILURE
    }
}
