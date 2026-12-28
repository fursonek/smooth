//! Optional custom island: a name, a small glyph and a link to open.
use serde::{Deserialize, Serialize};

const NAME_MAX: usize = 24;
const GLYPH_MAX: usize = 2;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomCfg {
    pub name: String,
    pub glyph: String,
    pub open: String,
}

fn trim_cap(value: &str, max: usize) -> String {
    let text = value.trim();
    let end = text.char_indices().nth(max).map_or(text.len(), |(i, _)| i);
    text[..end].trim_end().to_owned()
}

fn bad_char(c: char) -> bool {
    c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '`' | '{' | '}' | '|' | '\\' | '^')
}

fn web_url(text: &str) -> bool {
    let Some((scheme, rest)) = text.split_once("://") else { return false };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    if rest.is_empty() || rest.chars().any(bad_char) {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let port = |s: &str| s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u16>().is_ok();
    if let Some(v6) = authority.strip_prefix('[') {
        let Some((host, after)) = v6.split_once(']') else { return false };
        return host.parse::<std::net::Ipv6Addr>().is_ok() && (after.is_empty() || after.strip_prefix(':').is_some_and(port));
    }
    let (host, number) = authority.split_once(':').map_or((authority, None), |(host, p)| (host, Some(p)));
    number.is_none_or(port) && host.trim_end_matches('.').split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')))
}

impl CustomCfg {
    pub fn clean(&mut self) {
        self.name = trim_cap(&self.name, NAME_MAX);
        self.glyph = trim_cap(&self.glyph, GLYPH_MAX);
        let open = self.open.trim();
        self.open = if web_url(open) { open.to_owned() } else { String::new() };
    }

    pub fn label<'a>(&'a self, fallback: &'a str) -> &'a str {
        let name = self.name.trim();
        if name.is_empty() {
            fallback
        } else {
            name
        }
    }

    pub fn icon(&self, fallback: &str) -> String {
        let glyph = self.glyph.trim();
        if !glyph.is_empty() {
            return glyph.to_owned();
        }
        self.label(fallback).chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_trims_and_caps_fields() {
        let mut c = CustomCfg { name: "  Long custom island name over limit  ".into(), glyph: "  abcd  ".into(), open: "  https://example.com/path?q=1#top  ".into() };
        c.clean();
        assert_eq!(c.name, "Long custom island name");
        assert_eq!(c.glyph, "ab");
        assert_eq!(c.open, "https://example.com/path?q=1#top");
    }

    #[test]
    fn clean_keeps_two_glyph_chars() {
        let mut c = CustomCfg { glyph: "  🚀abc  ".into(), ..Default::default() };
        c.clean();
        assert_eq!(c.glyph, "🚀a");
    }

    #[test]
    fn clean_accepts_only_http_and_https_links() {
        for ok in ["http://example.com", "https://example.com/", "HTTPS://example.com/a?b=c", "https://example.com:8080/x", "https://[::1]:80/"] {
            let mut c = CustomCfg { open: format!("  {ok}  "), ..Default::default() };
            c.clean();
            assert_eq!(c.open, ok, "{ok}");
        }
        for bad in [
            "",
            "   ",
            "example.com",
            "ftp://example.com/file",
            "file:///C:/x",
            "javascript:alert(1)",
            "https://",
            "https:///path",
            "https://exa mple.com",
            "https://example.com:port",
            "https://example.com:65536",
            "https://example.com:1:2",
            "https://[invalid]/",
            "https://me@example.com/",
            "https://example.com\\x",
            "https://example.com/\"x\"",
        ] {
            let mut c = CustomCfg { open: bad.into(), ..Default::default() };
            c.clean();
            assert!(c.open.is_empty(), "{bad}");
        }
    }

    #[test]
    fn label_prefers_a_non_empty_name() {
        let c = CustomCfg { name: "  Weather  ".into(), ..Default::default() };
        assert_eq!(c.label("Fallback"), "Weather");
        let c = CustomCfg { name: "   ".into(), ..Default::default() };
        assert_eq!(c.label("Fallback"), "Fallback");
    }

    #[test]
    fn icon_uses_glyph_then_initial() {
        let mut c = CustomCfg { name: "weather".into(), glyph: "  wx  ".into(), ..Default::default() };
        assert_eq!(c.icon("Fallback"), "wx");
        c.glyph = "   ".into();
        assert_eq!(c.icon("Fallback"), "W");
        c.name = "   ".into();
        assert_eq!(c.icon("widget"), "W");
        assert_eq!(CustomCfg::default().icon(""), "");
    }
}
