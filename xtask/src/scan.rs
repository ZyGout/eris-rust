//! Placeholders in the code: the unfinished-work macros, the unfinished-work marker word, and
//! functions with an empty body.

use std::fs;
use std::path::{Path, PathBuf};

use syn::visit::Visit;

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    let mut items: Vec<PathBuf> = read.filter_map(Result::ok).map(|d| d.path()).collect();
    items.sort();
    for p in items {
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            rs_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

struct EmptyBodies<'a> {
    file: &'a str,
    found: Vec<String>,
}

impl EmptyBodies<'_> {
    fn check(&mut self, name: &syn::Ident, block: &syn::Block) {
        if block.stmts.is_empty() {
            let line = name.span().start().line;
            self.found
                .push(format!("{}:{line}: fn {name} has an empty body", self.file));
        }
    }
}

impl<'ast> Visit<'ast> for EmptyBodies<'_> {
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.check(&f.sig.ident, &f.block);
        syn::visit::visit_item_fn(self, f);
    }

    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.check(&f.sig.ident, &f.block);
        syn::visit::visit_impl_item_fn(self, f);
    }

    fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
        if let Some(block) = &f.default {
            self.check(&f.sig.ident, block);
        }
        syn::visit::visit_trait_item_fn(self, f);
    }
}

/// Scans `src/`, `tests/`, `examples/` and `xtask/src/` and returns every placeholder found.
pub fn scan(root: &Path) -> Vec<String> {
    // Built at run time so that this file does not match its own patterns.
    let word = ["TO", "DO"].concat();
    let macros = [["to", "do!"].concat(), ["unimpl", "emented!"].concat()];
    let mut files = Vec::new();
    for dir in ["src", "tests", "examples", "xtask/src"] {
        rs_files(&root.join(dir), &mut files);
    }
    let mut found = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string()
            .replace('\\', "/");
        let Ok(text) = fs::read_to_string(&path) else {
            found.push(format!("{rel}: unreadable"));
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            if line.contains(&word) {
                found.push(format!("{rel}:{}: {}", i + 1, line.trim()));
            }
            for m in &macros {
                if line.contains(m.as_str()) {
                    found.push(format!("{rel}:{}: {}", i + 1, line.trim()));
                }
            }
        }
        match syn::parse_file(&text) {
            Ok(file) => {
                let mut v = EmptyBodies {
                    file: &rel,
                    found: Vec::new(),
                };
                v.visit_file(&file);
                found.extend(v.found);
            }
            Err(e) => found.push(format!("{rel}: cannot be parsed: {e}")),
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_placeholders_and_empty_bodies() {
        let dir = std::env::temp_dir().join(format!("xtask-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        let unfinished = ["to", "do!()"].concat();
        let word = ["TO", "DO"].concat();
        let text = [
            format!("fn a() -> u8 {{ {unfinished} }}"),
            format!("// {word}: later"),
            "fn b() {}".to_string(),
            "struct S;".to_string(),
            "impl S { fn c(&self) {} fn d(&self) -> u8 { 1 } }".to_string(),
        ]
        .join("\n");
        fs::write(dir.join("src/lib.rs"), text).unwrap();
        let found = scan(&dir);
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(found.iter().any(|f| f.contains("fn b has an empty body")));
        assert!(found.iter().any(|f| f.contains("fn c has an empty body")));
        let _ = fs::remove_dir_all(&dir);
    }
}
