//! Source checks stay outside the shell so a broken catalogue cannot block the translator.
#[path = "../../../crates/core/catalogue.rs"]
mod catalogue;

use proc_macro2::{TokenStream, TokenTree};
use std::{collections::BTreeMap, fs, path::Path};
use syn::visit::{self, Visit};
use syn::{Expr, Lit, LitStr};

// Product names, keyboard shortcuts, units and example inputs.
const FIXED: &[&str] =
    &["A", "Windows", "GitHub", "Claude Code", "T3 Code", "Codex", "Segoe UI", "Alt+Tab", "Win+V", "Google", "DuckDuckGo", "Bing", "Brave", "°C", "°F", "https://…", r"C:\…\limits.json"];

#[derive(Default)]
struct Audit {
    keys: BTreeMap<String, String>,
    errors: Vec<String>,
}

struct Source<'a> {
    file: &'a Path,
    audit: &'a mut Audit,
}

impl Source<'_> {
    fn record(&mut self, lit: &LitStr, translated: bool) {
        let text = lit.value();
        let location = format!("{}:{}", self.file.display(), lit.span().start().line);
        if translated {
            self.audit.keys.entry(text).or_insert(location);
        } else if text.chars().any(char::is_alphabetic) && !FIXED.contains(&text.as_str()) {
            self.audit.errors.push(format!("{location}: untranslated UI literal {text:?}"));
        }
    }

    fn literal(&mut self, expr: &Expr, translated: bool) {
        match expr {
            Expr::Lit(syn::ExprLit { lit: Lit::Str(s), .. }) => self.record(s, translated),
            Expr::Reference(r) => self.literal(&r.expr, translated),
            Expr::Paren(p) => self.literal(&p.expr, translated),
            Expr::MethodCall(m) if m.method == "into" || m.method == "to_string" => self.literal(&m.receiver, translated),
            Expr::Macro(m) if !translated && m.mac.path.is_ident("format") => {
                if let Some(TokenTree::Literal(token)) = m.mac.tokens.clone().into_iter().next() {
                    if let Ok(s) = syn::parse2::<LitStr>(TokenTree::Literal(token).into()) {
                        let text = s.value();
                        if text.split('}').any(|part| part.split('{').next().unwrap().chars().any(char::is_alphabetic)) {
                            self.record(&s, false);
                        }
                    }
                }
            }
            Expr::If(i) => {
                if let Some(syn::Stmt::Expr(e, _)) = i.then_branch.stmts.last() {
                    self.literal(e, translated);
                }
                if let Some((_, e)) = &i.else_branch {
                    self.literal(e, translated);
                }
            }
            Expr::Block(b) => {
                if let Some(syn::Stmt::Expr(e, _)) = b.block.stmts.last() {
                    self.literal(e, translated);
                }
            }
            Expr::Match(m) => m.arms.iter().for_each(|a| self.literal(&a.body, translated)),
            _ => {}
        }
    }

    // Macro arguments are token trees, not necessarily Rust expressions (e.g. picks!).
    fn macro_keys(&mut self, tokens: TokenStream, picks: bool) {
        let mut tr = false;
        for token in tokens {
            match token {
                TokenTree::Group(g) if tr => {
                    if let Ok(lit) = syn::parse2::<LitStr>(g.stream()) {
                        self.record(&lit, true);
                    }
                }
                TokenTree::Group(g) => self.macro_keys(g.stream(), false),
                TokenTree::Literal(lit) if picks => {
                    if let Ok(s) = syn::parse2::<LitStr>(TokenTree::Literal(lit).into()) {
                        self.record(&s, false);
                    }
                }
                TokenTree::Ident(id) => {
                    tr = id == "tr";
                    continue;
                }
                _ => {}
            }
            tr = false;
        }
    }

    // These arrays carry English keys until a user searches or formats a date.
    fn table(&mut self, expr: &Expr) {
        match expr {
            Expr::Reference(r) => self.table(&r.expr),
            Expr::Array(a) => {
                for e in &a.elems {
                    match e {
                        Expr::Tuple(t) => self.literal(&t.elems[0], true),
                        _ => self.literal(e, true),
                    }
                }
            }
            _ => {}
        }
    }
}

impl<'ast> Visit<'ast> for Source<'_> {
    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        if m.ident != "tests" {
            visit::visit_item_mod(self, m);
        }
    }
    fn visit_item_const(&mut self, c: &'ast syn::ItemConst) {
        if matches!(c.ident.to_string().as_str(), "DAYS" | "SHORT" | "MONTHS" | "PAGES") {
            self.table(&c.expr);
        }
        visit::visit_item_const(self, c);
    }
    fn visit_local(&mut self, l: &'ast syn::Local) {
        if let (syn::Pat::Type(t), Some(init)) = (&l.pat, &l.init) {
            if matches!(&*t.pat, syn::Pat::Ident(p) if p.ident == "commands") {
                self.table(&init.expr);
            }
        }
        visit::visit_local(self, l);
    }
    fn visit_expr_call(&mut self, c: &'ast syn::ExprCall) {
        if let Expr::Path(p) = &*c.func {
            let name = &p.path.segments.last().unwrap().ident;
            if name == "tr" {
                if let Some(arg) = c.args.first() {
                    self.literal(arg, true);
                }
            } else if self.file.ends_with("menu.rs") && (name == "i" || name == "bad") && c.args.len() > 1 {
                self.literal(&c.args[1], false);
            }
        }
        visit::visit_expr_call(self, c);
    }
    fn visit_expr_method_call(&mut self, c: &'ast syn::ExprMethodCall) {
        match c.method.to_string().as_str() {
            "text" | "moving_text" | "center" | "right" | "para" | "spot" | "button" | "icon_button" | "toggle" | "slider" | "empty" | "field" | "edit" | "section" | "pick" | "row" | "switch"
            | "note" => {
                for arg in &c.args {
                    self.literal(arg, false);
                }
            }
            _ => {}
        }
        visit::visit_expr_method_call(self, c);
    }
    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        self.macro_keys(m.tokens.clone(), m.path.is_ident("picks"));
    }
}

fn walk(dir: &Path, audit: &mut Audit) {
    for file in fs::read_dir(dir).unwrap() {
        let path = file.unwrap().path();
        if path.is_dir() {
            walk(&path, audit);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let source = fs::read_to_string(&path).unwrap();
            let ast = syn::parse_file(&source).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            Source { file: &path, audit }.visit_file(&ast);
        }
    }
}

fn audit(out: Option<&Path>) -> Audit {
    let mut audit = Audit::default();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().join("crates");
    walk(&root, &mut audit);
    for file in fs::read_dir(root.join("core/src")).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "txt") && !catalogue::CATALOGUES.iter().any(|(tag, _)| path.file_stem().unwrap() == *tag) {
            audit.errors.push(format!("{}: unregistered catalogue", path.display()));
        }
    }
    for &(tag, forms) in catalogue::CATALOGUES {
        let path = root.join(format!("core/src/{tag}.txt"));
        let text = fs::read_to_string(&path).unwrap_or_else(|e| {
            audit.errors.push(format!("{}: {e}", path.display()));
            String::new()
        });
        let entries = catalogue::parse(&path, &text, forms, &mut audit.errors);
        let mut pending = String::new();
        for (key, location) in &audit.keys {
            if !entries.contains_key(key.as_str()) {
                audit.errors.push(format!("{location}: missing [{tag}] {key}"));
                pending.push_str(&format!("{key} = \n"));
            }
        }
        for key in entries.keys() {
            if !audit.keys.contains_key(*key) {
                audit.errors.push(format!("{}: unused key {key}", path.display()));
            }
        }
        if let Some(dir) = out {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join(format!("{tag}.txt")), pending).unwrap();
        }
    }
    audit
}

fn main() -> std::process::ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let result = match args.first().map(String::as_str) {
        None => audit(None),
        Some("pending") => audit(Some(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/i18n/pending"))),
        _ => panic!("usage: cargo run -p smooth-i18n -- [pending]"),
    };
    for error in &result.errors {
        eprintln!("{error}");
    }
    println!("{} keys, {} catalogues, {} issues", result.keys.len(), catalogue::CATALOGUES.len(), result.errors.len());
    if result.errors.is_empty() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interface() {
        let result = audit(None);
        assert!(result.errors.is_empty(), "{}", result.errors.join("\n"));
    }

    #[test]
    fn invalid_catalogues() {
        let mut errors = Vec::new();
        let text = "OK = 好\nOK = 好\nBroken\nName {x} = {y}\nOne|Many = A|B\nEmpty = \nBraces = }";
        catalogue::parse(Path::new("test.txt"), text, 1, &mut errors);
        assert_eq!(errors.len(), 6);
    }

    #[test]
    fn scan() {
        let mut audit = Audit::default();
        let ast = syn::parse_file(
            r##"fn demo() {
            // tr("ignored")
            ui.text(tr(
                r#"Raw"#,
            ));
            picks!(tr("A\"B") => 1);
            ui.spot(r, "Untranslated", 1.0, a);
            ui.text(&format!("Hello {name}"));
            ui.text(&format!("{percent:.1}%"));
        }"##,
        )
        .unwrap();
        Source { file: Path::new("test.rs"), audit: &mut audit }.visit_file(&ast);
        assert_eq!(audit.keys.keys().collect::<Vec<_>>(), ["A\"B", "Raw"]);
        assert_eq!(audit.errors.len(), 2);
        assert!(audit.errors[0].contains("Untranslated"));
        assert!(audit.errors[1].contains("Hello"));
    }
}
