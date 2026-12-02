//! Index of the items defined in the crate (`src/`), built with `syn`, to check that the Rust
//! symbols named by the status files exist.
//!
//! Paths start at the crate root without `crate::`: `structures::message::Message`,
//! `structures::message::Message::content` (field), `structures::message::Message::delete`
//! (method), `constants::Intents::GUILDS` (associated or bitflags constant).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use proc_macro2::{TokenStream, TokenTree};
use syn::{Fields, ImplItem, Item, TraitItem, Type};

/// The symbol index.
#[derive(Default)]
pub struct Symbols {
    /// Every known path.
    pub paths: HashSet<String>,
    /// Problems met while parsing (unreadable files, syntax errors).
    pub problems: Vec<String>,
}

impl Symbols {
    /// Whether `path` (with or without a `crate::` or `eris_rust::` prefix) exists.
    pub fn contains(&self, path: &str) -> bool {
        let p = path.trim();
        let p = p
            .strip_prefix("crate::")
            .or_else(|| p.strip_prefix("eris_rust::"))
            .unwrap_or(p);
        self.paths.contains(p)
    }
}

struct PendingImpl {
    module: String,
    self_name: String,
    members: Vec<String>,
}

fn join(module: &str, name: &str) -> String {
    if module.is_empty() {
        name.to_string()
    } else {
        format!("{module}::{name}")
    }
}

fn type_name(ty: &Type) -> Option<String> {
    match ty {
        Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        Type::Reference(r) => type_name(&r.elem),
        Type::Paren(p) => type_name(&p.elem),
        Type::Group(g) => type_name(&g.elem),
        _ => None,
    }
}

/// `structure! { #[doc] pub struct Name { fields } client; }` (the crate's structure macro) ->
/// ("Name", [field names]).
fn structure_item(tokens: &TokenStream) -> Option<(String, Vec<String>)> {
    let trees: Vec<TokenTree> = tokens.clone().into_iter().collect();
    let at = trees
        .iter()
        .position(|t| matches!(t, TokenTree::Ident(id) if id == "struct"))?;
    let TokenTree::Ident(name) = trees.get(at + 1)? else {
        return None;
    };
    let body = trees[at + 2..].iter().find_map(|t| match t {
        TokenTree::Group(g) if g.delimiter() == proc_macro2::Delimiter::Brace => Some(g.clone()),
        _ => None,
    })?;
    let fields: syn::FieldsNamed = syn::parse2(TokenStream::from(TokenTree::Group(body))).ok()?;
    let mut names: Vec<String> = fields
        .named
        .iter()
        .filter_map(|f| f.ident.as_ref().map(ToString::to_string))
        .collect();
    // `client;` after the fields adds the client handle; the macro also implements `Debug`.
    if trees[at + 2..]
        .iter()
        .any(|t| matches!(t, TokenTree::Ident(id) if id == "client"))
    {
        names.push("client".to_string());
    }
    names.push("fmt".to_string());
    Some((name.to_string(), names))
}

/// `snowflakes! { #[doc] Name, ... }` (the crate's id macro) -> the type names it declares.
fn snowflake_items(tokens: &TokenStream) -> Vec<String> {
    let mut out = Vec::new();
    let mut after_hash = false;
    for t in tokens.clone() {
        match t {
            TokenTree::Punct(p) if p.as_char() == '#' => after_hash = true,
            TokenTree::Group(_) if after_hash => after_hash = false,
            TokenTree::Ident(id) => out.push(id.to_string()),
            _ => after_hash = false,
        }
    }
    out
}

/// What the id macro defines on each id type.
const SNOWFLAKE_MEMBERS: &[&str] = &["new", "get", "created_at", "cast", "fmt", "from_str"];

/// `bitflags! { pub struct Name: Ty { const A = ...; ... } }` -> ("Name", ["A", ...]).
fn bitflags_items(tokens: &TokenStream) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let trees: Vec<TokenTree> = tokens.clone().into_iter().collect();
    let mut i = 0;
    while i < trees.len() {
        if let TokenTree::Ident(id) = &trees[i]
            && id == "struct"
            && let Some(TokenTree::Ident(name)) = trees.get(i + 1)
        {
            let mut j = i + 2;
            while j < trees.len() {
                if let TokenTree::Group(g) = &trees[j]
                    && g.delimiter() == proc_macro2::Delimiter::Brace
                {
                    let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                    let mut consts = Vec::new();
                    for (k, t) in inner.iter().enumerate() {
                        if let TokenTree::Ident(kw) = t
                            && kw == "const"
                            && let Some(TokenTree::Ident(c)) = inner.get(k + 1)
                        {
                            consts.push(c.to_string());
                        }
                    }
                    out.push((name.to_string(), consts));
                    i = j;
                    break;
                }
                j += 1;
            }
        }
        i += 1;
    }
    out
}

struct Walker {
    symbols: Symbols,
    /// Type name -> modules that define it.
    type_modules: HashMap<String, Vec<String>>,
    impls: Vec<PendingImpl>,
}

impl Walker {
    fn add(&mut self, path: String) {
        self.symbols.paths.insert(path);
    }

    fn define_type(&mut self, module: &str, name: &str) {
        self.add(join(module, name));
        self.type_modules
            .entry(name.to_string())
            .or_default()
            .push(module.to_string());
    }

    fn items(&mut self, items: &[Item], module: &str, dir: &Path, is_mod_root: bool, file_stem: &str) {
        for item in items {
            match item {
                Item::Struct(s) => {
                    let name = s.ident.to_string();
                    self.define_type(module, &name);
                    if let Fields::Named(f) = &s.fields {
                        for field in &f.named {
                            if let Some(id) = &field.ident {
                                self.add(join(module, &format!("{name}::{id}")));
                            }
                        }
                    }
                }
                Item::Enum(e) => {
                    let name = e.ident.to_string();
                    self.define_type(module, &name);
                    for v in &e.variants {
                        let vpath = join(module, &format!("{name}::{}", v.ident));
                        if let Fields::Named(f) = &v.fields {
                            for field in &f.named {
                                if let Some(id) = &field.ident {
                                    self.add(format!("{vpath}::{id}"));
                                }
                            }
                        }
                        self.add(vpath);
                    }
                }
                Item::Union(u) => self.define_type(module, &u.ident.to_string()),
                Item::Type(t) => self.define_type(module, &t.ident.to_string()),
                Item::Trait(t) => {
                    let name = t.ident.to_string();
                    self.define_type(module, &name);
                    for ti in &t.items {
                        let member = match ti {
                            TraitItem::Fn(f) => Some(f.sig.ident.to_string()),
                            TraitItem::Const(c) => Some(c.ident.to_string()),
                            TraitItem::Type(t) => Some(t.ident.to_string()),
                            _ => None,
                        };
                        if let Some(m) = member {
                            self.add(join(module, &format!("{name}::{m}")));
                        }
                    }
                }
                Item::Fn(f) => self.add(join(module, &f.sig.ident.to_string())),
                Item::Const(c) => self.add(join(module, &c.ident.to_string())),
                Item::Static(s) => self.add(join(module, &s.ident.to_string())),
                Item::Macro(m) => {
                    let last = m.mac.path.segments.last().map(|s| s.ident.to_string());
                    if let Some(name) = &m.ident {
                        let exported = m.attrs.iter().any(|a| a.path().is_ident("macro_export"));
                        self.add(if exported {
                            name.to_string()
                        } else {
                            join(module, &name.to_string())
                        });
                    } else if last.as_deref() == Some("structure") {
                        if let Some((name, fields)) = structure_item(&m.mac.tokens) {
                            self.define_type(module, &name);
                            for f in fields {
                                self.add(join(module, &format!("{name}::{f}")));
                            }
                        } else {
                            self.symbols
                                .problems
                                .push(format!("{module}: a structure! invocation could not be read"));
                        }
                    } else if last.as_deref() == Some("snowflakes") {
                        for name in snowflake_items(&m.mac.tokens) {
                            self.define_type(module, &name);
                            for member in SNOWFLAKE_MEMBERS {
                                self.add(join(module, &format!("{name}::{member}")));
                            }
                        }
                    } else if last.as_deref() == Some("display_id") {
                        // `display_id!(Name)` implements `Display` for a type defined elsewhere.
                        if let Some(TokenTree::Ident(name)) = m.mac.tokens.clone().into_iter().next() {
                            self.impls.push(PendingImpl {
                                module: module.to_string(),
                                self_name: name.to_string(),
                                members: vec!["fmt".to_string()],
                            });
                        }
                    } else if last.as_deref() == Some("bitflags") {
                        for (name, consts) in bitflags_items(&m.mac.tokens) {
                            self.define_type(module, &name);
                            for c in consts {
                                self.add(join(module, &format!("{name}::{c}")));
                            }
                        }
                    }
                }
                Item::Impl(i) => {
                    if let Some(self_name) = type_name(&i.self_ty) {
                        let members = i
                            .items
                            .iter()
                            .filter_map(|ii| match ii {
                                ImplItem::Fn(f) => Some(f.sig.ident.to_string()),
                                ImplItem::Const(c) => Some(c.ident.to_string()),
                                ImplItem::Type(t) => Some(t.ident.to_string()),
                                _ => None,
                            })
                            .collect();
                        self.impls.push(PendingImpl {
                            module: module.to_string(),
                            self_name,
                            members,
                        });
                    }
                }
                Item::Mod(m) => {
                    let name = m.ident.to_string();
                    let child = join(module, &name);
                    self.add(child.clone());
                    // Directory that holds the child module's own submodules.
                    let child_dir = if is_mod_root {
                        dir.join(&name)
                    } else {
                        dir.join(file_stem).join(&name)
                    };
                    if let Some((_, inner)) = &m.content {
                        self.items(inner, &child, &child_dir, true, &name);
                    } else {
                        let base = if is_mod_root {
                            dir.to_path_buf()
                        } else {
                            dir.join(file_stem)
                        };
                        let candidates = [base.join(format!("{name}.rs")), base.join(&name).join("mod.rs")];
                        match candidates.iter().find(|c| c.exists()) {
                            Some(path) => {
                                let mod_root = path.file_name().is_some_and(|f| f == "mod.rs");
                                self.file(path, &child, mod_root, &name);
                            }
                            None => self
                                .symbols
                                .problems
                                .push(format!("module {child}: no file in {}", base.display())),
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn file(&mut self, path: &Path, module: &str, is_mod_root: bool, stem: &str) {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                self.symbols.problems.push(format!("{}: {e}", path.display()));
                return;
            }
        };
        match syn::parse_file(&text) {
            Ok(file) => {
                let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
                self.items(&file.items, module, &dir, is_mod_root, stem);
            }
            Err(e) => self.symbols.problems.push(format!("{}: {e}", path.display())),
        }
    }
}

/// Indexes the crate rooted at `src/lib.rs`.
pub fn index(root: &Path) -> Symbols {
    let mut w = Walker {
        symbols: Symbols::default(),
        type_modules: HashMap::new(),
        impls: Vec::new(),
    };
    let lib = root.join("src").join("lib.rs");
    if lib.exists() {
        w.file(&lib, "", true, "lib");
    } else {
        w.symbols.problems.push("src/lib.rs is missing".to_string());
    }
    let impls = std::mem::take(&mut w.impls);
    for imp in impls {
        // Methods belong to the module that defines the type when that module is unique.
        let module = match w.type_modules.get(&imp.self_name).map(Vec::as_slice) {
            Some([only]) => only.clone(),
            _ => imp.module.clone(),
        };
        for m in imp.members {
            w.add(join(&module, &format!("{}::{m}", imp.self_name)));
        }
    }
    w.symbols
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_crate(tag: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("xtask-symbols-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for (path, text) in files {
            let p = dir.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        dir
    }

    #[test]
    fn indexes_modules_items_fields_methods_and_bitflags() {
        let dir = temp_crate(
            "items",
            &[
                (
                    "src/lib.rs",
                    "pub mod a;\npub mod b { pub mod c; }\n#[macro_export]\nmacro_rules! m { () => { 1 } }\n",
                ),
                (
                    "src/a.rs",
                    "pub mod inner;\npub struct S { pub x: u8 }\npub enum E { V { y: u8 }, W }\nimpl S { pub fn go(&self) -> u8 { 1 } pub const K: u8 = 2; }\npub trait T { fn t(&self); }\npub const C: u8 = 1;\n",
                ),
                ("src/a/inner.rs", "pub fn f() -> u8 { 3 }\n"),
                (
                    "src/b/c.rs",
                    "bitflags::bitflags! { pub struct Flags: u64 { const ONE = 1; const TWO = 2; } }\nimpl crate::a::S { pub fn other(&self) -> u8 { 4 } }\nstructure! {\n    /// Doc.\n    pub struct Made {\n        /// Field.\n        pub id: u64,\n        pub name: Option<String>,\n    }\n    client;\n}\nimpl Made { pub fn go(&self) {} }\ndisplay_id!(Made);\nsnowflakes! {\n    /// A doc.\n    OneId,\n    TwoId,\n}\n",
                ),
            ],
        );
        let s = index(&dir);
        assert!(s.problems.is_empty(), "{:?}", s.problems);
        for p in [
            "a",
            "a::S",
            "a::S::x",
            "a::S::go",
            "a::S::K",
            "a::S::other",
            "a::E::V",
            "a::E::V::y",
            "a::E::W",
            "a::T::t",
            "a::C",
            "a::inner::f",
            "b::c::Flags",
            "b::c::Flags::ONE",
            "b::c::Flags::TWO",
            "b::c::Made",
            "b::c::Made::id",
            "b::c::Made::name",
            "b::c::Made::go",
            "b::c::Made::client",
            "b::c::Made::fmt",
            "b::c::OneId",
            "b::c::OneId::created_at",
            "b::c::TwoId::new",
            "m",
        ] {
            assert!(s.contains(p), "missing {p}");
        }
        assert!(s.contains("crate::a::S::x"));
        assert!(s.contains("eris_rust::a::S"));
        assert!(!s.contains("a::S::missing"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reports_a_missing_module_file() {
        let dir = temp_crate("missing", &[("src/lib.rs", "mod nowhere;\n")]);
        let s = index(&dir);
        assert_eq!(s.problems.len(), 1, "{:?}", s.problems);
        let _ = fs::remove_dir_all(&dir);
    }
}
