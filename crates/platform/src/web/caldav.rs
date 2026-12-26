//! Discover and read event calendars within one HTTPS authority.
use super::{request, DavRequest, LIMIT};
use smooth_core::{config::CalDav, date::Date};
use windows::core::*;
use windows::Data::Xml::Dom::{IXmlNode, XmlDocument, XmlLoadSettings, XmlNodeList};
use windows::Foundation::PropertyValue;
use windows::Win32::Foundation::{LocalFree, E_INVALIDARG, HLOCAL};
use windows::Win32::Networking::WinHttp::{WinHttpCrackUrl, ICU_REJECT_USERPWD, URL_COMPONENTS, WINHTTP_INTERNET_SCHEME_HTTPS};
use windows::Win32::Security::Cryptography::*;

fn validate_url(url: &str) -> Result<()> {
    if !url.starts_with("https://") || url.contains(['#', '\\']) || url.contains(char::is_whitespace) || url.contains(char::is_control) {
        return Err(E_INVALIDARG.into());
    }
    let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, ..Default::default() };
    unsafe { WinHttpCrackUrl(&url.encode_utf16().collect::<Vec<_>>(), ICU_REJECT_USERPWD.0, &mut u)? };
    if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS || u.dwHostNameLength == 0 {
        return Err(E_INVALIDARG.into());
    }
    Ok(())
}

fn crypt(url: &str, user: &str, bytes: &[u8], protect: bool) -> Result<Vec<u8>> {
    validate_url(url)?;
    if user.is_empty() || user.contains(':') || user.contains(char::is_control) {
        return Err(E_INVALIDARG.into());
    }
    let blob = |b: &[u8]| CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr().cast_mut() };
    let scope = format!("Smooth CalDAV\n{url}\n{user}");
    let entropy = blob(scope.as_bytes());
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if protect {
            CryptProtectData(&blob(bytes), None, Some(&entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)?;
        } else {
            CryptUnprotectData(&blob(bytes), None, Some(&entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)?;
        }
        let data = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = data.to_vec();
        data.fill(0);
        let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
        Ok(copy)
    }
}

pub fn account(url: &str, user: &str, password: &str) -> Result<CalDav> {
    if password.is_empty() || password.contains(char::is_control) {
        return Err(E_INVALIDARG.into());
    }
    let sealed = crypt(url, user, password.as_bytes(), true)?.iter().map(|b| format!("{b:02x}")).collect();
    Ok(CalDav { color: None, name: String::new(), url: url.into(), user: user.into(), sealed })
}

fn password(a: &CalDav) -> Result<String> {
    if a.sealed.is_empty() || !a.sealed.len().is_multiple_of(2) || !a.sealed.is_ascii() {
        return Err(E_INVALIDARG.into());
    }
    let bytes = (0..a.sealed.len()).step_by(2).map(|i| u8::from_str_radix(&a.sealed[i..i + 2], 16)).collect::<std::result::Result<Vec<_>, _>>().map_err(|_| E_INVALIDARG)?;
    String::from_utf8(crypt(&a.url, &a.user, &bytes, false)?).map_err(|_| E_INVALIDARG.into())
}

fn query(from: Date, to: Date) -> String {
    // Pad the UTC bounds for floating dates and time zones. The ICS reader trims to local days.
    let utc = |d: Date| format!("{:04}{:02}{:02}T000000Z", d.y, d.m, d.d);
    format!(
        r#"<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
<d:prop><c:calendar-data/></d:prop>
<c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT">
<c:time-range start="{}" end="{}"/>
</c:comp-filter></c:comp-filter></c:filter></c:calendar-query>"#,
        utc(from.add(-2)),
        utc(to.add(2))
    )
}

pub fn get(a: &CalDav, from: Date, to: Date) -> Result<(String, Option<u32>)> {
    let password = password(a)?;
    let xml = send(&a.url, DavRequest { method: w!("REPORT"), depth: 1, user: &a.user, password: &password, body: &query(from, to) })?;
    // The colour belongs to the collection. A server may support REPORT but reject this extra property.
    let body = r#"<d:propfind xmlns:d="DAV:" xmlns:i="http://apple.com/ns/ical/"><d:prop><i:calendar-color/></d:prop></d:propfind>"#;
    let color = send(&a.url, DavRequest { method: w!("PROPFIND"), depth: 0, user: &a.user, password: &password, body })
        .and_then(|s| {
            let (list, ns) = responses(&s)?;
            collection_color(&list.Item(0)?, &ns)
        })
        .unwrap_or(a.color);
    Ok((xml, color))
}

fn collection_color(node: &IXmlNode, ns: &IInspectable) -> Result<Option<u32>> {
    let color = node.SelectSingleNodeNS(h!("d:propstat[contains(concat(normalize-space(d:status),' '),' 200 ')]/d:prop/i:calendar-color"), ns);
    match color {
        Ok(value) => Ok(smooth_core::ics::color(&value.InnerText()?.to_string())),
        Err(_) if node.SelectNodesNS(h!("d:propstat[contains(concat(normalize-space(d:status),' '),' 404 ')]/d:prop/i:calendar-color"), ns)?.Length()? != 0 => Ok(None),
        Err(e) => Err(e),
    }
}

fn send(url: &str, dav: DavRequest) -> Result<String> {
    let bytes = request(url, LIMIT, |_| {}, Some(dav))?;
    if bytes.len() > LIMIT {
        return Err(E_INVALIDARG.into());
    }
    String::from_utf8(bytes).map_err(|_| E_INVALIDARG.into())
}

fn responses(xml: &str) -> Result<(XmlNodeList, IInspectable)> {
    if xml.len() > LIMIT {
        return Err(E_INVALIDARG.into());
    }
    let settings = XmlLoadSettings::new()?;
    settings.SetProhibitDtd(true)?;
    settings.SetResolveExternals(false)?;
    settings.SetMaxElementDepth(32)?;
    let doc = XmlDocument::new()?;
    doc.LoadXmlWithSettings(&HSTRING::from(xml.trim_start_matches('\u{feff}')), &settings)?;
    let ns = PropertyValue::CreateString(h!("xmlns:d='DAV:' xmlns:c='urn:ietf:params:xml:ns:caldav' xmlns:i='http://apple.com/ns/ical/'"))?;
    let root = doc.SelectSingleNodeNS(h!("/d:multistatus"), &ns)?;
    let responses = root.SelectNodesNS(h!("d:response"), &ns)?;
    if responses.Length()? == 0 && root.SelectNodes(h!("*"))?.Length()? != 0 {
        return Err(E_INVALIDARG.into());
    }
    Ok((responses, ns))
}

/// Reject partial failures so a bad response cannot replace a good cache.
pub fn calendars(xml: &str) -> Result<Vec<String>> {
    let (responses, ns) = responses(xml)?;
    let mut calendars = Vec::new();
    for i in 0..responses.Length()? {
        let response = responses.Item(i)?;
        let node = response.SelectSingleNodeNS(h!("d:propstat[contains(concat(normalize-space(d:status),' '),' 200 ')]/d:prop/c:calendar-data"), &ns)?;
        let text = node.InnerText()?.to_string();
        if !text.trim().starts_with("BEGIN:VCALENDAR") || !text.contains("BEGIN:VEVENT") || !text.contains("END:VEVENT") || !text.trim().ends_with("END:VCALENDAR") {
            return Err(E_INVALIDARG.into());
        }
        calendars.push(text);
    }
    Ok(calendars)
}

// A server-supplied href must never send credentials to a different authority.
fn within(origin: &str, href: &str) -> Option<String> {
    let href = href.trim();
    let url = if href.starts_with('/') && !href.starts_with("//") {
        format!("{origin}{href}")
    } else {
        let (host, path) = href.strip_prefix("https://")?.split_once('/')?;
        if !origin[8..].eq_ignore_ascii_case(host) {
            return None;
        }
        format!("{origin}/{path}")
    };
    validate_url(&url).ok()?;
    Some(url)
}

const PROPERTIES: &str = r#"<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop>
<d:current-user-principal/><c:calendar-home-set/><d:resourcetype/><d:displayname/><i:calendar-color xmlns:i="http://apple.com/ns/ical/"/><c:supported-calendar-component-set/>
</d:prop></d:propfind>"#;

pub fn discover(a: &CalDav) -> Result<Vec<CalDav>> {
    let secret = password(a)?;
    find(a, &secret, |url, depth| send(url, DavRequest { method: w!("PROPFIND"), depth, user: &a.user, password: &secret, body: PROPERTIES }))
}

fn find(a: &CalDav, secret: &str, fetch: impl Fn(&str, u8) -> Result<String>) -> Result<Vec<CalDav>> {
    let host = a.url[8..].split(['/', '?']).next().ok_or(E_INVALIDARG)?;
    let origin = format!("https://{host}");
    let links = |url: &str| -> Result<_> {
        let (list, ns) = responses(&fetch(url, 0)?)?;
        let root = list.Item(0)?;
        let urls = |path: &HSTRING| -> Result<Vec<String>> {
            let nodes = root.SelectNodesNS(path, &ns)?;
            let mut out = vec![];
            for i in 0..nodes.Length()? {
                if let Some(url) = within(&origin, &nodes.Item(i)?.InnerText()?.to_string()) {
                    if !out.contains(&url) {
                        out.push(url);
                    }
                }
            }
            Ok(out)
        };
        let homes = urls(h!("d:propstat[contains(concat(normalize-space(d:status),' '),' 200 ')]/d:prop/c:calendar-home-set/d:href"))?;
        let principals = urls(h!("d:propstat[contains(concat(normalize-space(d:status),' '),' 200 ')]/d:prop/d:current-user-principal/d:href"))?;
        Ok((homes, principals))
    };
    let (mut homes, principals) = links(&a.url)?;
    if homes.is_empty() {
        if let Some(principal) = principals.first().filter(|url| **url != a.url) {
            homes = links(principal)?.0;
        }
    }
    if homes.is_empty() {
        homes.push(a.url.clone());
    }
    let mut found = vec![];
    for home in homes {
        let (list, ns) = responses(&fetch(&home, 1)?)?;
        for i in 0..list.Length()? {
            let node: IXmlNode = list.Item(i)?;
            let Ok(props) = node.SelectSingleNodeNS(h!("d:propstat[contains(concat(normalize-space(d:status),' '),' 200 ')]/d:prop[d:resourcetype/c:calendar]"), &ns) else { continue };
            if props.SelectNodesNS(h!("c:supported-calendar-component-set[not(c:comp[@name='VEVENT'])]"), &ns)?.Length()? != 0 {
                continue;
            }
            let href = node.SelectSingleNodeNS(h!("d:href"), &ns)?.InnerText()?.to_string();
            let Some(url) = within(&origin, &href) else { continue };
            if found.iter().any(|c: &CalDav| c.url == url) {
                continue;
            }
            let mut calendar = account(&url, &a.user, secret)?;
            calendar.color = collection_color(&node, &ns).ok().flatten();
            if let Ok(name) = props.SelectSingleNodeNS(h!("d:displayname"), &ns) {
                calendar.name = name.InnerText()?.to_string().trim().to_owned();
            }
            found.push(calendar);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    #[test]
    fn discovery_stays_on_the_server_and_selects_event_calendars() {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).unwrap() };
        let a = account("https://example.org/dav/", "me", "test").unwrap();
        let found = find(&a, "test", |url, depth| {
            let response = |href: &str, props: &str| format!("<response><href>{href}</href><propstat><prop>{props}</prop><status>HTTP/1.1 200 OK</status></propstat></response>");
            let calendar =
                "<resourcetype><c:calendar/></resourcetype><displayname>Home &amp; work</displayname><apple:calendar-color xmlns:apple='http://apple.com/ns/ical/'>#DA3478FF</apple:calendar-color>";
            let body = match (url, depth) {
                ("https://example.org/dav/", 0) => response("/dav/", "<current-user-principal><href>/me/</href></current-user-principal>"),
                ("https://example.org/me/", 0) => response("/me/", "<c:calendar-home-set><href>https://example.org/home/</href><href>https://other.example/</href></c:calendar-home-set>"),
                ("https://example.org/home/", 1) => {
                    response("/home/a/", calendar)
                        + &response("//other.example/", calendar)
                        + &response("https://example.org:8443/", calendar)
                        + &response("/tasks/", &format!("{calendar}<c:supported-calendar-component-set><c:comp name='VTODO'/></c:supported-calendar-component-set>"))
                        + &response("/addressbook/", "<resourcetype><collection/></resourcetype>")
                }
                _ => panic!("unexpected PROPFIND {url}"),
            };
            Ok(format!("<multistatus xmlns='DAV:' xmlns:c='urn:ietf:params:xml:ns:caldav'>{body}</multistatus>"))
        })
        .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].url, "https://example.org/home/a/");
        assert_eq!(found[0].name, "Home & work");
        assert_eq!(found[0].color, Some(0xda3478));
        assert_eq!(password(&found[0]).unwrap(), "test");
        unsafe { CoUninitialize() };
    }

    #[test]
    fn collection_colour_may_change_or_be_removed() {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).unwrap() };
        for (code, expected) in [(200, Some(0x7812ca)), (404, None)] {
            let xml = format!("<multistatus xmlns='DAV:'><response><propstat><prop><calendar-color xmlns='http://apple.com/ns/ical/'>#7812ca</calendar-color></prop><status>HTTP/1.1 {code}</status></propstat></response></multistatus>");
            let (list, ns) = responses(&xml).unwrap();
            assert_eq!(collection_color(&list.Item(0).unwrap(), &ns).unwrap(), expected);
        }
        unsafe { CoUninitialize() };
    }

    #[test]
    fn only_the_same_account_can_reuse_a_password() {
        let mut a = account("https://example.org:8443/calendar/", "me@example.org", " pąss ").unwrap();
        assert!(!a.sealed.contains("pąss"));
        assert_eq!(password(&a).unwrap(), " pąss ");
        a.user.push('x');
        assert!(password(&a).is_err());
        a.user.pop();
        a.url = "https://other.example.org/".into();
        assert!(password(&a).is_err());
        for url in ["http://example.org/", "https://me:pwd@example.org/", "https:///home", "https://example.org/#fragment"] {
            assert!(account(url, "me", "test").is_err(), "{url}");
        }
    }

    #[test]
    fn report_reads_events_and_rejects_failed_or_unsafe_responses() {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).unwrap() };
        let day = Date::new(2026, 12, 31);
        assert!(query(day, day.add(1)).contains(r#"start="20261229T000000Z" end="20270103T000000Z""#));
        let xml = r#"<multistatus xmlns="DAV:" xmlns:x="urn:ietf:params:xml:ns:caldav">
<response><propstat><prop><x:calendar-data>BEGIN:VCALENDAR
BEGIN:VEVENT
SUMMARY:Tea &amp; coffee
DTSTART:20261231T150000Z
END:VEVENT
END:VCALENDAR</x:calendar-data></prop><status>HTTP/1.1 200 OK</status></propstat></response>
</multistatus>"#;
        let docs = calendars(xml).unwrap();
        let events = smooth_core::ics::events(&docs[0], day, day.add(1), &|t| t);
        assert_eq!(events[0].title, "Tea & coffee");
        assert!(calendars(&xml.replace("200 OK", "403 Forbidden")).is_err());
        assert!(calendars(&xml.replace("END:VEVENT", "")).is_err());
        assert!(calendars("<multistatus xmlns='DAV:'><error/></multistatus>").is_err());
        assert!(calendars("<html/>").is_err());
        assert!(calendars("<!DOCTYPE a><multistatus xmlns='DAV:'/>").is_err());
        assert!(calendars("<D:multistatus xmlns:D='DAV:'/>").unwrap().is_empty());
        unsafe { CoUninitialize() };
    }
}
