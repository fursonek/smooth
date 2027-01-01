//! Read calendar metadata during sign-in. Never follow a DAV reference to another origin.
use super::request;
use smooth_core::addons::{valid_endpoint, Collection};
use windows::core::*;
use windows::Data::Xml::Dom::{IXmlNode, XmlDocument, XmlLoadSettings};
use windows::Foundation::Uri;
use windows::Win32::Foundation::E_INVALIDARG;

const PROPS: &str = "*[local-name()='propstat'][contains(*[local-name()='status'], ' 200')]/*[local-name()='prop']";

fn response(xml: &[u8]) -> Result<Vec<IXmlNode>> {
    let settings = XmlLoadSettings::new()?;
    settings.SetProhibitDtd(true)?;
    settings.SetResolveExternals(false)?;
    settings.SetMaxElementDepth(32)?;
    let doc = XmlDocument::new()?;
    let text = std::str::from_utf8(xml).map_err(|_| Error::from(E_INVALIDARG))?;
    doc.LoadXmlWithSettings(&HSTRING::from(text.trim_start_matches('\u{feff}')), &settings)?;
    let nodes = doc.SelectNodes(h!("/*[local-name()='multistatus' and namespace-uri()='DAV:']/*[local-name()='response']"))?;
    let n = nodes.Length()?;
    if n == 0 || n > 1024 {
        return Err(E_INVALIDARG.into());
    }
    (0..n).map(|i| nodes.Item(i)).collect()
}

fn text(row: &IXmlNode, path: &str) -> Option<String> {
    let node = row.SelectSingleNode(&HSTRING::from(path)).ok()?;
    let s = node.InnerText().ok()?.to_string_lossy();
    (!s.trim().is_empty()).then(|| s.trim().into())
}

fn property(row: &IXmlNode, name: &str) -> Option<String> {
    text(row, &format!("{PROPS}/*[local-name()='{name}']"))
}

fn resolve(base: &str, href: &str) -> Result<String> {
    if href.is_empty() || href.contains(['\\', '#', '?']) || href.chars().any(char::is_control) {
        return Err(E_INVALIDARG.into());
    }
    let base = Uri::CreateUri(&HSTRING::from(base))?;
    let url = base.CombineUri(&HSTRING::from(href))?;
    let value = url.AbsoluteUri()?.to_string_lossy();
    if !valid_endpoint(&value) || base.Host()? != url.Host()? || base.Port()? != url.Port()? {
        return Err(E_INVALIDARG.into());
    }
    Ok(value)
}

fn is_calendar(row: &IXmlNode) -> bool {
    let query = format!("{PROPS}/*[local-name()='resourcetype']/*[local-name()='calendar' and namespace-uri()='urn:ietf:params:xml:ns:caldav']");
    row.SelectSingleNode(&HSTRING::from(query)).is_ok()
}

pub fn discover(url: &str, user: &[u16], password: &[u16]) -> Result<Vec<Collection>> {
    if !valid_endpoint(url) || user.last() != Some(&0) || password.last() != Some(&0) {
        return Err(E_INVALIDARG.into());
    }
    discover_with(url, |url, children| response(&request(url, 512 << 10, |_| {}, Some((user, password, children)))?))
}

fn discover_with(url: &str, mut find: impl FnMut(&str, bool) -> Result<Vec<IXmlNode>>) -> Result<Vec<Collection>> {
    let mut base = url.to_owned();
    let mut rows = find(url, false)?;
    if !is_calendar(&rows[0]) {
        let mut home = property(&rows[0], "calendar-home-set");
        if home.is_none() {
            if let Some(principal) = property(&rows[0], "current-user-principal") {
                base = resolve(url, &principal)?;
                home = property(&find(&base, false)?[0], "calendar-home-set");
            }
        }
        base = match home {
            Some(path) => resolve(&base, &path)?,
            None => url.to_owned(),
        };
        rows = find(&base, true)?;
    }
    let mut calendars = Vec::new();
    for row in rows.iter().filter(|r| is_calendar(r)) {
        let unsupported = format!("{PROPS}/*[local-name()='supported-calendar-component-set'][not(*[local-name()='comp' and @name='VEVENT'])]");
        if row.SelectSingleNode(&HSTRING::from(unsupported)).is_ok() {
            continue;
        }
        let Some(href) = text(row, "*[local-name()='href']") else { continue };
        let url = resolve(&base, &href)?;
        if calendars.iter().any(|c: &Collection| c.url == url) {
            continue;
        }
        let name = property(row, "displayname").unwrap_or_else(|| href.trim_end_matches('/').rsplit('/').next().unwrap_or(&href).into());
        let name = name.chars().filter(|c| !c.is_control()).take(128).collect();
        let color = property(row, "calendar-color").and_then(|s| s.get(..7).map(str::to_owned)).filter(|s| s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())).unwrap_or_default();
        calendars.push(Collection { id: format!("{:032x}", GUID::new()?.to_u128()), url, name, color, local_color: String::new(), enabled: false });
    }
    if calendars.is_empty() {
        return Err(E_INVALIDARG.into());
    }
    Ok(calendars)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discovery_follows_only_same_origin_and_reads_calendar_metadata() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let base = "https://calendar.test/dav/";
        assert!(resolve(base, "//other.test/").is_err());
        assert!(resolve(base, "https://calendar.test:8443/").is_err());
        assert!(resolve(base, "http://calendar.test/").is_err());
        assert!(response(b"<html/>").is_err());
        assert!(response(b"<!DOCTYPE x><x/>").is_err());
        let list = discover_with(base, |url, depth| {
            let props = match (url, depth) {
                ("https://calendar.test/dav/", false) => "<current-user-principal><href>/me/</href></current-user-principal>",
                ("https://calendar.test/me/", false) => "<c:calendar-home-set><href>/home/</href></c:calendar-home-set>",
                ("https://calendar.test/home/", true) => "<resourcetype><c:calendar/></resourcetype><displayname>Work</displayname><calendar-color>#f472b6ff</calendar-color>",
                _ => panic!(),
            };
            response(format!("<multistatus xmlns='DAV:' xmlns:c='urn:ietf:params:xml:ns:caldav'><response><href>/home/work/</href><propstat><prop>{props}</prop><status>HTTP/1.1 200 OK</status></propstat></response></multistatus>").as_bytes())
        }).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Work");
        assert_eq!(list[0].color, "#f472b6");
        assert!(!list[0].enabled);
    }
}
