//! Your own modules: TOML files in the data folder that add commands to Start and search.
//! A module is data, never code. Parsing, matching, placeholders and argument quoting live here.
use crate::search;
use serde::Deserialize;
use std::collections::HashSet;

/// The only format this version reads.
pub const FORMAT: u32 = 1;
const MAX_COMMANDS: usize = 100;
const MAX_KEYWORDS: usize = 16;
const MAX_ARGUMENTS: usize = 32;
const MAX_URL: usize = 4096;
const MAX_TEXT: usize = 4096;
const MAX_PROGRAM: usize = 1024;
const MAX_ARGUMENT: usize = 1024;

/// A picture the interface already has, chosen by name in the module file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Icon {
    #[default]
    Link,
    Globe,
    Search,
    Settings,
    Folder,
    File,
    Code,
    Bolt,
    Copy,
    Window,
}

impl Icon {
    fn parse(s: &str) -> Result<Icon, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "link" => Ok(Icon::Link),
            "globe" => Ok(Icon::Globe),
            "search" => Ok(Icon::Search),
            "settings" => Ok(Icon::Settings),
            "folder" => Ok(Icon::Folder),
            "file" => Ok(Icon::File),
            "code" => Ok(Icon::Code),
            "bolt" => Ok(Icon::Bolt),
            "copy" => Ok(Icon::Copy),
            "window" => Ok(Icon::Window),
            other => Err(format!("unknown icon \"{other}\" (use link, globe, search, settings, folder, file, code, bolt, copy or window)")),
        }
    }
}

/// What a module may do when one of its results is chosen. Shown in the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Powers {
    pub open: bool,
    pub run: bool,
    pub admin: bool,
    pub copy: bool,
}

impl Powers {
    fn add(&mut self, other: Powers) {
        self.open |= other.open;
        self.run |= other.run;
        self.admin |= other.admin;
        self.copy |= other.copy;
    }
}

/// What happens when a result is chosen. Already filled in with the query and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Open { target: String },
    Run { program: String, args: Vec<String>, admin: bool },
    Copy { text: String },
}

/// One thing a module found in what was typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub title: String,
    pub sub: String,
    pub icon: Icon,
    pub action: Action,
    pub score: i32,
}

/// A parsed and checked module file. See `docs/MODULES.md` for the format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    id: String,
    name: String,
    description: String,
    version: String,
    author: String,
    commands: Vec<Command>,
    powers: Powers,
}

impl Module {
    /// Read one `.toml` module. Mistakes are reported with the line or command where they are.
    pub fn parse(text: &str) -> Result<Module, String> {
        let raw: RawModule = toml::from_str(text).map_err(|e| parse_error(text, &e))?;
        Module::from_raw(raw)
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn description(&self) -> &str {
        &self.description
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn author(&self) -> &str {
        &self.author
    }
    pub fn command_count(&self) -> usize {
        self.commands.len()
    }
    /// Each command: its title, its subtitle and the folded keywords that answer it.
    pub fn commands(&self) -> impl Iterator<Item = (&str, &str, &[String])> {
        self.commands.iter().map(|c| (c.title.as_str(), c.subtitle.as_str(), c.keywords.as_slice()))
    }
    pub fn powers(&self) -> Powers {
        self.powers
    }
    /// Commands whose keyword starts what was typed, with a score to sort them by.
    pub fn search(&self, query: &str) -> Vec<Answer> {
        let q = query.trim();
        if q.is_empty() {
            return vec![];
        }
        let norm: Vec<char> = q.chars().map(search::fold).collect();
        let mut out = Vec::new();
        for c in &self.commands {
            let mut best: Option<usize> = None;
            for kw in &c.keywords {
                let n = kw.chars().count();
                if norm.len() < n || !norm[..n].iter().copied().eq(kw.chars()) {
                    continue;
                }
                if norm.len() > n && !norm[n].is_whitespace() {
                    continue;
                }
                if best.is_none_or(|b| n > b) {
                    best = Some(n);
                }
            }
            let Some(n) = best else { continue };
            let args: String = q.chars().skip(n).collect::<String>().trim().to_string();
            if !args.is_empty() && !c.uses_input {
                continue;
            }
            let title = if args.is_empty() { c.title.clone() } else { format!("{}: {}", c.title, args) };
            let sub = if c.subtitle.is_empty() { self.description.clone() } else { c.subtitle.clone() };
            let action = c.action.eval(q, &args);
            let bonus = if args.is_empty() { 12 } else { 0 };
            // Above the built-in web shortcuts (950) and typed addresses (940), below a timer
            // (990) and the calculator (1000).
            out.push(Answer { title, sub, icon: c.icon, action, score: 970 + n as i32 * 2 + bonus });
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.score));
        out
    }

    fn from_raw(raw: RawModule) -> Result<Module, String> {
        if let Some(v) = raw.format {
            if v != FORMAT {
                return Err(format!("unsupported format {v}; this version reads format {FORMAT}"));
            }
        }
        let id = module_id(&raw.id)?;
        let name = line(&raw.name, "name", 64)?;
        let name = if name.is_empty() { id.clone() } else { name };
        let description = line(&raw.description, "description", 300)?;
        let version = line(&raw.version, "version", 32)?;
        let author = line(&raw.author, "author", 64)?;
        if raw.commands.is_empty() {
            return Err("a module needs at least one [[commands]] entry".into());
        }
        if raw.commands.len() > MAX_COMMANDS {
            return Err(format!("a module can have at most {MAX_COMMANDS} commands"));
        }
        let mut seen = HashSet::new();
        let mut commands = Vec::with_capacity(raw.commands.len());
        let mut powers = Powers::default();
        for (at, raw) in raw.commands.into_iter().enumerate() {
            let problem = |m: String| format!("command {}: {m}", at + 1);
            let title = line(&raw.title, "title", 100).map_err(problem)?;
            if title.is_empty() {
                return Err(problem("missing title".into()));
            }
            let subtitle = line(&raw.subtitle, "subtitle", 200).map_err(problem)?;
            if raw.keywords.is_empty() {
                return Err(problem("needs at least one keyword".into()));
            }
            let mut keywords = Vec::new();
            for k in raw.keywords {
                let k = keyword(&k).map_err(problem)?;
                if !keywords.contains(&k) {
                    keywords.push(k);
                }
            }
            for k in &keywords {
                if !seen.insert(k.clone()) {
                    return Err(problem(format!("keyword \"{k}\" is already used by another command")));
                }
            }
            if keywords.len() > MAX_KEYWORDS {
                return Err(problem(format!("can have at most {MAX_KEYWORDS} keywords")));
            }
            let icon = match &raw.icon {
                Some(i) => Icon::parse(i).map_err(problem)?,
                None => Icon::Link,
            };
            let Some(action) = raw.action else {
                return Err(problem("missing action".into()));
            };
            let (action, own) = ActionTemplate::from_raw(action).map_err(|e| problem(format!("action: {e}")))?;
            let uses_input = action.uses_input();
            powers.add(own);
            commands.push(Command { title, subtitle, keywords, icon, uses_input, action });
        }
        Ok(Module { id, name, description, version, author, commands, powers })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Command {
    title: String,
    subtitle: String,
    /// Folded to lowercase and stripped of accents, like `search::score`.
    keywords: Vec<String>,
    icon: Icon,
    uses_input: bool,
    action: ActionTemplate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Text(String),
    Var(Var),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Var {
    Query,
    Args,
    QueryEncoded,
    ArgsEncoded,
}

impl Var {
    fn value(self, query: &str, args: &str) -> String {
        match self {
            Var::Query => query.to_string(),
            Var::Args => args.to_string(),
            Var::QueryEncoded => search::encode(query),
            Var::ArgsEncoded => search::encode(args),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ActionTemplate {
    Open { target: Vec<Part> },
    Run { program: String, args: Vec<Vec<Part>>, admin: bool },
    Copy { text: Vec<Part> },
}

impl ActionTemplate {
    fn from_raw(raw: RawAction) -> Result<(ActionTemplate, Powers), String> {
        let mut powers = Powers::default();
        let action = match raw {
            RawAction::Open { target } => {
                let target = target.trim();
                if target.is_empty() {
                    return Err("target is empty".into());
                }
                powers.open = true;
                ActionTemplate::Open { target: compile(target, "target", MAX_URL, false)? }
            }
            RawAction::Run { program, args, admin } => {
                let program = line(&program, "program", MAX_PROGRAM)?;
                if program.is_empty() {
                    return Err("program is empty".into());
                }
                if args.len() > MAX_ARGUMENTS {
                    return Err(format!("can have at most {MAX_ARGUMENTS} arguments"));
                }
                let mut compiled = Vec::with_capacity(args.len());
                for (i, a) in args.iter().enumerate() {
                    compiled.push(compile(a, &format!("argument {}", i + 1), MAX_ARGUMENT, false)?);
                }
                powers.run = true;
                powers.admin = admin;
                ActionTemplate::Run { program, args: compiled, admin }
            }
            RawAction::Copy { text } => {
                if text.is_empty() {
                    return Err("text is empty".into());
                }
                powers.copy = true;
                ActionTemplate::Copy { text: compile(&text, "text", MAX_TEXT, true)? }
            }
        };
        Ok((action, powers))
    }
    fn uses_input(&self) -> bool {
        let has = |parts: &[Part]| parts.iter().any(|p| matches!(p, Part::Var(_)));
        match self {
            ActionTemplate::Open { target } => has(target),
            ActionTemplate::Run { args, .. } => args.iter().any(|a| has(a)),
            ActionTemplate::Copy { text } => has(text),
        }
    }
    fn eval(&self, query: &str, args: &str) -> Action {
        match self {
            ActionTemplate::Open { target } => Action::Open { target: render(target, query, args) },
            ActionTemplate::Run { program, args: list, admin } => Action::Run { program: program.clone(), args: list.iter().map(|a| render(a, query, args)).collect(), admin: *admin },
            ActionTemplate::Copy { text } => Action::Copy { text: render(text, query, args) },
        }
    }
}

fn render(parts: &[Part], query: &str, args: &str) -> String {
    let mut out = String::new();
    for p in parts {
        match p {
            Part::Text(t) => out.push_str(t),
            Part::Var(v) => out.push_str(&v.value(query, args)),
        }
    }
    out
}

fn compile(s: &str, what: &str, max: usize, multiline: bool) -> Result<Vec<Part>, String> {
    if s.chars().count() > max {
        return Err(format!("{what} is longer than {max} characters"));
    }
    for c in s.chars() {
        if c == '\n' || c == '\r' || c == '\t' {
            if !multiline {
                return Err(format!("{what} must be a single line without control characters"));
            }
        } else if c.is_control() {
            return Err(format!("{what} contains control characters"));
        }
    }
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '{' => {
                if it.peek() == Some(&'{') {
                    it.next();
                    text.push('{');
                    continue;
                }
                let mut name = String::new();
                let mut closed = false;
                for n in it.by_ref() {
                    if n == '}' {
                        closed = true;
                        break;
                    }
                    name.push(n);
                }
                if !closed {
                    return Err(format!("{what}: unclosed \"{{\" (write \"{{{{\" for a literal brace)"));
                }
                let var = match name.as_str() {
                    "query" => Var::Query,
                    "args" => Var::Args,
                    "query_encoded" => Var::QueryEncoded,
                    "args_encoded" => Var::ArgsEncoded,
                    _ => return Err(format!("{what}: unknown placeholder \"{{{name}}}\" (use {{query}}, {{args}}, {{query_encoded}} or {{args_encoded}})")),
                };
                if !text.is_empty() {
                    parts.push(Part::Text(std::mem::take(&mut text)));
                }
                parts.push(Part::Var(var));
            }
            '}' => {
                if it.peek() == Some(&'}') {
                    it.next();
                    text.push('}');
                } else {
                    return Err(format!("{what}: unmatched \"}}\" (write \"}}}}\" for a literal brace)"));
                }
            }
            _ => text.push(c),
        }
    }
    if !text.is_empty() {
        parts.push(Part::Text(text));
    }
    Ok(parts)
}

fn line(s: &str, what: &str, max: usize) -> Result<String, String> {
    let s = s.trim();
    if s.chars().count() > max {
        return Err(format!("{what} is longer than {max} characters"));
    }
    if s.chars().any(char::is_control) {
        return Err(format!("{what} must be a single line without control characters"));
    }
    Ok(s.to_string())
}

fn module_id(raw: &str) -> Result<String, String> {
    let id = raw.trim().to_ascii_lowercase();
    if id.is_empty() {
        return Err("missing field `id`".into());
    }
    let bytes = id.as_bytes();
    if bytes.len() > 64 || !bytes[0].is_ascii_alphanumeric() || !bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-._".contains(b)) {
        return Err("id must be 1-64 characters of a-z, 0-9, dot, dash or underscore, starting with a letter or digit".into());
    }
    Ok(id)
}

fn keyword(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("keyword is empty".into());
    }
    if s.chars().count() > 32 {
        return Err(format!("keyword \"{s}\" is longer than 32 characters"));
    }
    if s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("keyword \"{s}\" must be one word"));
    }
    Ok(s.chars().map(search::fold).collect())
}

fn parse_error(text: &str, e: &toml::de::Error) -> String {
    match e.span() {
        Some(span) => {
            let at = span.start.min(text.len());
            let line = text.as_bytes()[..at].iter().filter(|&&b| b == b'\n').count() + 1;
            format!("line {line}: {}", e.message())
        }
        None => e.message().to_string(),
    }
}

/// Quote arguments the way Windows programs read them from a command line.
pub fn command_line(args: &[String]) -> String {
    args.iter().map(|a| quote_arg(a)).collect::<Vec<_>>().join(" ")
}

fn quote_arg(a: &str) -> String {
    if !a.is_empty() && !a.chars().any(|c| c.is_whitespace() || c == '"') {
        return a.to_string();
    }
    let mut out = String::from("\"");
    let mut slashes = 0usize;
    for c in a.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                for _ in 0..=slashes * 2 {
                    out.push('\\');
                }
                out.push('"');
                slashes = 0;
            }
            _ => {
                for _ in 0..slashes {
                    out.push('\\');
                }
                out.push(c);
                slashes = 0;
            }
        }
    }
    for _ in 0..slashes * 2 {
        out.push('\\');
    }
    out.push('"');
    out
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawModule {
    #[serde(default)]
    format: Option<u32>,
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    commands: Vec<RawCommand>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCommand {
    #[serde(default)]
    title: String,
    #[serde(default)]
    subtitle: String,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    action: Option<RawAction>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum RawAction {
    Open {
        #[serde(default)]
        target: String,
    },
    Run {
        #[serde(default)]
        program: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        admin: bool,
    },
    Copy {
        #[serde(default)]
        text: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../../examples/modules/getting-started.toml");

    fn module(commands: &str) -> Result<Module, String> {
        Module::parse(&format!("id = \"test\"\nname = \"Test\"\ndescription = \"For tests\"\n{commands}"))
    }

    fn one(command: &str) -> Module {
        match module(command) {
            Ok(m) => m,
            Err(e) => panic!("module did not parse: {e}"),
        }
    }

    #[test]
    fn the_example_is_a_working_module() {
        let m = Module::parse(EXAMPLE).unwrap();
        assert_eq!((m.id(), m.name(), m.command_count()), ("getting-started", "Getting started", 4));
        assert_eq!(m.powers(), Powers { open: true, run: true, admin: false, copy: true });
        let a = m.search("qw rust lang");
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].title, "Qwant: rust lang");
        assert_eq!(a[0].sub, "Search the web with Qwant");
        assert_eq!(a[0].icon, Icon::Search);
        assert_eq!(a[0].action, Action::Open { target: "https://www.qwant.com/?q=rust%20lang".into() });
        let a = m.search("inbox");
        assert_eq!(a[0].action, Action::Open { target: "https://github.com/notifications".into() });
        assert!(m.search("inbox later").is_empty());
        let a = m.search("explore C:\\Games");
        assert_eq!(a[0].action, Action::Run { program: "explorer.exe".into(), args: vec![r"C:\Games".into()], admin: false });
        let a = m.search("sig Ada");
        assert_eq!(a[0].action, Action::Copy { text: "Best regards,\nAda".into() });
        assert!(m.search("   ").is_empty());
        assert!(m.search("not a keyword").is_empty());
    }

    #[test]
    fn keywords_start_the_query_as_whole_words() {
        let m = one("[[commands]]\ntitle = \"Find\"\nkeywords = [\"gh\", \"github\"]\naction = { type = \"open\", target = \"https://example.com/{args}\" }\n");
        assert_eq!(m.search("gh rust")[0].title, "Find: rust");
        assert_eq!(m.search("GH rust")[0].action, Action::Open { target: "https://example.com/rust".into() });
        // `ghost` must not match `gh`.
        assert!(m.search("ghost").is_empty());
        assert_eq!(m.search("github")[0].action, Action::Open { target: "https://example.com/".into() });
        assert_eq!(m.search("  github\tx  ")[0].title, "Find: x");
        // The longer keyword wins when both match the same query.
        let m = one("[[commands]]\ntitle = \"Both\"\nkeywords = [\"a\", \"ab\"]\naction = { type = \"copy\", text = \"{args}\" }\n");
        assert_eq!(m.search("ab cd")[0].action, Action::Copy { text: "cd".into() });
        assert_eq!(m.search("a cd")[0].action, Action::Copy { text: "cd".into() });
        assert!(m.search("abc").is_empty());
    }

    #[test]
    fn keywords_ignore_case_and_accents() {
        let m = one("[[commands]]\ntitle = \"Polish\"\nkeywords = [\"żółw\"]\naction = { type = \"copy\", text = \"{args}\" }\n");
        assert_eq!(m.search("ZOLW test")[0].action, Action::Copy { text: "test".into() });
        assert_eq!(m.search("żółw test")[0].action, Action::Copy { text: "test".into() });
    }

    #[test]
    fn placeholders_are_filled_and_encoded() {
        let m =
            one("[[commands]]\ntitle = \"Go\"\nkeywords = [\"go\"]\naction = { type = \"open\", target = \"https://example.com/?q={args_encoded}&all={query_encoded}&raw={query}&brace={{x}}\" }\n");
        let a = m.search("go zażółć gęślą");
        assert_eq!(
            a[0].action,
            Action::Open {
                target: "https://example.com/?q=za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85&all=go%20za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85&raw=go zażółć gęślą&brace={x}".into()
            }
        );
    }

    #[test]
    fn static_commands_do_not_take_extra_words() {
        let m = one("[[commands]]\ntitle = \"Mail\"\nkeywords = [\"mail\"]\naction = { type = \"open\", target = \"https://mail.example.com\" }\n");
        assert_eq!(m.search("mail")[0].title, "Mail");
        assert_eq!(m.search("mail")[0].sub, "For tests");
        assert!(m.search("mail bob").is_empty());
        let m = one("[[commands]]\ntitle = \"Quote\"\nkeywords = [\"q\"]\naction = { type = \"copy\", text = \"{query}\" }\n");
        assert_eq!(m.search("q mail bob")[0].action, Action::Copy { text: "q mail bob".into() });
    }

    #[test]
    fn run_arguments_and_admin_are_kept() {
        let m = one("[[commands]]\ntitle = \"Tool\"\nkeywords = [\"tool\"]\nicon = \"code\"\naction = { type = \"run\", program = \"C:\\\\Tools\\\\tool.exe\", args = [\"--name\", \"{args}\", \"\"] , admin = true }\n");
        assert_eq!(m.powers(), Powers { open: false, run: true, admin: true, copy: false });
        let a = m.search("tool two words");
        assert_eq!(a[0].icon, Icon::Code);
        assert_eq!(a[0].action, Action::Run { program: r"C:\Tools\tool.exe".into(), args: vec!["--name".into(), "two words".into(), String::new()], admin: true });
    }

    #[test]
    fn windows_arguments_are_quoted() {
        let args = vec![r"C:\My Folder\".to_string(), r#"a"b"#.into(), String::new(), "plain".into(), "a\\b".into(), "a\\\\\"b".into()];
        assert_eq!(command_line(&args), r#""C:\My Folder\\" "a\"b" "" plain a\b "a\\\\\"b""#);
        assert_eq!(command_line(&[]), "");
        assert_eq!(command_line(&["one".into()]), "one");
    }

    #[test]
    fn a_module_needs_a_valid_shape() {
        let bad = |text: &str, want: &str| {
            let e = match Module::parse(text) {
                Ok(_) => panic!("accepted invalid module: {text}"),
                Err(e) => e,
            };
            assert!(e.contains(want), "{e:?} should contain {want:?}");
        };
        let good = "id = \"a\"\n[[commands]]\ntitle = \"T\"\nkeywords = [\"k\"]\naction = { type = \"open\", target = \"https://x\" }\n";
        assert!(Module::parse(good).is_ok());
        bad("", "missing field `id`");
        bad("id = \"A B\"\n[[commands]]\ntitle = \"T\"\nkeywords = [\"k\"]\naction = { type = \"open\", target = \"https://x\" }\n", "id must be");
        bad("format = 2\nid = \"a\"\n[[commands]]\ntitle = \"T\"\nkeywords = [\"k\"]\naction = { type = \"open\", target = \"https://x\" }\n", "unsupported format 2");
        bad("id = \"a\"\nwat = 1\n[[commands]]\ntitle = \"T\"\nkeywords = [\"k\"]\naction = { type = \"open\", target = \"https://x\" }\n", "unknown field `wat`");
        bad("id = \"a\"\n", "at least one [[commands]]");
        bad(good.replace("title = \"T\"\n", "").as_str(), "missing title");
        bad(good.replace("keywords = [\"k\"]", "keywords = []").as_str(), "at least one keyword");
        bad(good.replace("[\"k\"]", "[\"two words\"]").as_str(), "must be one word");
        bad(good.replace("action =", "icon = \"nope\"\naction =").as_str(), "unknown icon");
        bad(good.replace("target = \"https://x\"", "target = \"\"").as_str(), "target is empty");
        bad(good.replace("type = \"open\", target = \"https://x\"", "type = \"nope\"").as_str(), "unknown variant");
        bad(good.replace("target = \"https://x\"", "target = \"https://x\", extra = 1").as_str(), "unknown field");
        bad(good.replace("action = { type = \"open\", target = \"https://x\" }", "action = { type = \"run\", program = \"\" }").as_str(), "program is empty");
        bad(good.replace("action = { type = \"open\", target = \"https://x\" }", "action = { type = \"copy\", text = \"\" }").as_str(), "text is empty");
        bad(good.replace("https://x", "https://x/{what}").as_str(), "unknown placeholder");
        bad(good.replace("https://x", "https://x/{args").as_str(), "unclosed");
        bad(good.replace("https://x", "https://x/}").as_str(), "unmatched");
        bad(good.replace("https://x", "https://x/a\\nb").as_str(), "single line");
        bad(
            "id = \"a\"\n[[commands]]\ntitle = \"T\"\nkeywords = [\"k\"]\naction = { type = \"copy\", text = \"{args}\" }\n[[commands]]\ntitle = \"U\"\nkeywords = [\"K\"]\naction = { type = \"copy\", text = \"x\" }\n",
            "already used",
        );
    }

    #[test]
    fn toml_mistakes_name_the_line() {
        let e = Module::parse("id = \"a\"\nname = [\n").unwrap_err();
        assert!(e.starts_with("line 2:") || e.starts_with("line 3:"), "{e}");
    }
}
