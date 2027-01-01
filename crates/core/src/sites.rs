//! Which website a window of a browser shows, told from its title and the history the browser keeps.

/// What stands in front of a website among the apps of the screen time.
const MARK: &str = "site:";

pub fn key(host: &str) -> String {
    format!("{MARK}{host}")
}
pub fn host_of(key: &str) -> Option<&str> {
    key.strip_prefix(MARK)
}

/// A browser whose history can be read.
#[derive(Debug, PartialEq)]
pub struct Browser {
    exe: &'static str,
    /// What it puts behind the title of a page.
    name: &'static str,
    /// Where it keeps its profiles, below `%LOCALAPPDATA%`.
    pub folder: &'static str,
}
pub const BROWSERS: [Browser; 3] = [
    Browser { exe: "chrome.exe", name: "Google Chrome", folder: r"Google\Chrome\User Data" },
    Browser { exe: "brave.exe", name: "Brave", folder: r"BraveSoftware\Brave-Browser\User Data" },
    Browser { exe: "vivaldi.exe", name: "Vivaldi", folder: r"Vivaldi\User Data" },
];
impl Browser {
    pub fn of(exe: &str) -> Option<&'static Browser> {
        let file = exe.rsplit(['\\', '/']).next()?;
        BROWSERS.iter().find(|b| b.exe.eq_ignore_ascii_case(file))
    }
    /// The title of the page in a window with this title. Web apps in a window of their own do not name the browser.
    pub fn page(&self, title: &str) -> Option<String> {
        // Which dash it is depends on the language.
        let page = title.trim_end().strip_suffix(self.name)?.trim_end().strip_suffix(['-', '–', '—'])?;
        Some(plain(page)).filter(|p| !p.is_empty())
    }
}

/// Without what is counted in it: "(3) Inbox" and "Inbox (12)" are the same page as "Inbox".
fn plain(title: &str) -> String {
    let counts =
        |w: &&str| w.strip_prefix('(').and_then(|w| w.strip_suffix(')')).is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()) && n.chars().all(|c| c.is_ascii_digit() || ",.+".contains(c)));
    title.split_whitespace().filter(|w| !counts(w)).collect::<Vec<_>>().join(" ")
}

/// Whose page it is. Only websites have one.
fn host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let place = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let name = match place.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => place,
    };
    let name = name.to_ascii_lowercase();
    let name = name.strip_prefix("www.").unwrap_or(&name);
    (!name.is_empty()).then(|| name.to_string())
}

/// The website of the page with this title. `history`: address and title, the last visit first.
pub fn find<'a>(page: &str, mut history: impl Iterator<Item = (&'a str, &'a str)>) -> Option<String> {
    history.find_map(|(url, title)| if plain(title) == page { host(url) } else { None })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_window_tells_its_page() {
        let chrome = Browser::of(r"C:\Program Files\Google\Chrome\Application\Chrome.exe").unwrap();
        for (title, page) in [
            ("Rust - Google Chrome", Some("Rust")),
            ("(3) A – B - YouTube - Google Chrome", Some("A – B - YouTube")),
            ("Posteingang (1,204) - Gmail – Google Chrome", Some("Posteingang - Gmail")),
            ("Report (draft) - Google Chrome", Some("Report (draft)")),
            ("Google Chrome", None),
            (" - Google Chrome", None),
            ("A web app", None),
        ] {
            assert_eq!(chrome.page(title).as_deref(), page, "{title}");
        }
        assert_eq!(Browser::of(r"C:\chrome.exe\notepad.exe"), None);
        assert_eq!(Browser::of(""), None);
    }
    #[test]
    fn an_address_tells_its_host() {
        for (url, name) in [
            ("https://www.youtube.com/watch?v=1", Some("youtube.com")),
            ("http://me:pw@Docs.Example.org:8080?x", Some("docs.example.org")),
            ("http://[::1]:80/", Some("[::1]")),
            ("http://[::1]/", Some("[::1]")),
            ("file:///C:/x.html", None),
            ("chrome://settings", None),
            ("https:///x", None),
        ] {
            assert_eq!(host(url).as_deref(), name, "{url}");
        }
    }
    #[test]
    fn the_last_visit_counts() {
        let history = [("file:///a", "Home"), ("https://new.example/", "Home"), ("https://old.example/", "Home"), ("https://mail.example/", "(2) Inbox")];
        let of = |p: &str| find(p, history.into_iter());
        assert_eq!(of("Home").as_deref(), Some("new.example"));
        assert_eq!(of("Inbox").as_deref(), Some("mail.example"));
        assert_eq!(of("Private"), None);
    }
}
