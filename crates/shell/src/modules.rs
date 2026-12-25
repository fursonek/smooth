//! Modules of your own: TOML files in the `modules` folder next to the settings.
//! `smooth_core::module` parses and matches them; this reads the folder and turns answers into results.
use crate::state::*;
use crate::ui::g;
use smooth_core::i18n::tr;
use smooth_core::module::{Answer, Icon, Module};
use std::path::PathBuf;

/// Where module files live: `%LOCALAPPDATA%\Smooth\modules` (or `$SMOOTH_HOME\modules`).
pub fn dir() -> PathBuf {
    smooth_platform::util::data_dir().join("modules")
}

/// One `.toml` file in the modules folder, read or not.
#[derive(Clone, Debug)]
pub struct Entry {
    pub file: String,
    /// `None` when the file is not a valid module; `error` says why.
    pub module: Option<Module>,
    pub error: Option<String>,
}

/// The modules found when the folder was last read.
#[derive(Clone, Debug, Default)]
pub struct Store {
    pub entries: Vec<Entry>,
}

impl Store {
    /// Read every `.toml` file in the modules folder, in file name order.
    pub fn load() -> Store {
        Store::load_from(&dir())
    }
    fn load_from(dir: &std::path::Path) -> Store {
        let _ = std::fs::create_dir_all(dir);
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("toml"))).collect())
            .unwrap_or_default();
        files.sort();
        let mut entries: Vec<Entry> = vec![];
        for path in files {
            let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let parsed = match std::fs::read_to_string(&path) {
                Ok(text) => Module::parse(&text),
                Err(e) => Err(e.to_string()),
            };
            match parsed {
                Ok(module) => {
                    if let Some(other) = entries.iter().find(|e| e.module.as_ref().is_some_and(|m| m.id() == module.id())) {
                        let error = format!("id \"{}\" is already used by {}", module.id(), other.file);
                        entries.push(Entry { file, module: None, error: Some(error) });
                    } else {
                        entries.push(Entry { file, module: Some(module), error: None });
                    }
                }
                Err(error) => entries.push(Entry { file, module: None, error: Some(error) }),
            }
        }
        Store { entries }
    }
    /// The valid module with this id, if one is installed.
    pub fn module(&self, id: &str) -> Option<&Module> {
        self.entries.iter().filter_map(|e| e.module.as_ref()).find(|m| m.id() == id)
    }
    /// The valid modules switched on in the settings.
    pub fn enabled<'a>(&'a self, cfg: &'a smooth_core::config::Config) -> impl Iterator<Item = &'a Module> + 'a {
        cfg.modules.enabled.iter().filter_map(|id| self.module(id))
    }
}

/// What switched-on modules answer for `query`.
pub fn hits(st: &State, query: &str) -> Vec<Hit> {
    let mut v = vec![];
    for m in st.modules.enabled(&st.cfg) {
        for a in m.search(query) {
            v.push(answer_hit(m, a));
        }
    }
    v
}

fn answer_hit(m: &Module, a: Answer) -> Hit {
    Hit { title: a.title, sub: a.sub, icon: IconRef::Glyph(icon(a.icon)), act: Act::Module(m.id().to_string(), a.action), kind: tr("Module"), more: vec![], score: a.score }
}

fn icon(i: Icon) -> char {
    match i {
        Icon::Link => g::LINK,
        Icon::Globe => g::GLOBE,
        Icon::Search => g::SEARCH,
        Icon::Settings => g::SETTINGS,
        Icon::Folder => g::FOLDER,
        Icon::File => g::FILE,
        Icon::Code => g::CODE,
        Icon::Bolt => g::BOLT,
        Icon::Copy => g::COPY,
        Icon::Window => g::WINDOW,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_valid_files_and_reports_the_rest() {
        let dir = std::env::temp_dir().join(format!("smooth-modules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let good = "id = \"good\"\n[[commands]]\ntitle = \"T\"\nkeywords = [\"k\"]\naction = { type = \"copy\", text = \"{args}\" }\n";
        std::fs::write(dir.join("a.toml"), good).unwrap();
        std::fs::write(dir.join("b.toml"), good.replace("good", "other")).unwrap();
        std::fs::write(dir.join("c.toml"), good).unwrap();
        std::fs::write(dir.join("d.txt"), good).unwrap();
        std::fs::write(dir.join("e.toml"), "id = \"bad\"\n").unwrap();
        let store = Store::load_from(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(store.entries.len(), 4);
        assert_eq!(store.entries.iter().map(|e| e.file.as_str()).collect::<Vec<_>>(), ["a.toml", "b.toml", "c.toml", "e.toml"]);
        assert_eq!(store.module("good").map(Module::name), Some("good"));
        assert_eq!(store.module("other").map(Module::name), Some("other"));
        assert_eq!(store.module("bad"), None);
        assert!(store.entries[2].error.as_deref().is_some_and(|e| e.contains("already used by a.toml")));
        assert!(store.entries[3].error.as_deref().is_some_and(|e| e.contains("at least one")));
    }
}
