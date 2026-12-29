//! Ask the Windows notification service to perform the default action of one stored toast.
//! A sender can keep the destination entirely in the original toast's Activated handler.
use super::{database, decode, tell, Click, Note, EPOCH, SECOND};
use crate::sqlite::Db;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows::core::*;
use windows::Data::Xml::Dom::{XmlDocument, XmlLoadSettings};
use windows::Win32::Foundation::{E_ACCESSDENIED, E_NOINTERFACE, E_NOTIMPL, S_OK};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_LOCAL_SERVER};

// NotificationController.dll, INotificationController (IUnknown). Undocumented, verified on Windows 11.
// The ten methods preceding ActivateNotification are unused. Never provide a button ID, reply or activation arguments.
const CONTROLLER: GUID = GUID::from_u128(0x1ffe4ffd_25b1_40b1_a1ea_ef633353bb4e);

#[interface("2537d644-8c2f-4449-b8b6-10928822630c")]
unsafe trait INotificationController: IUnknown {
    fn a(&self) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn d(&self) -> HRESULT;
    fn e(&self) -> HRESULT;
    fn f(&self) -> HRESULT;
    fn g(&self) -> HRESULT;
    fn h(&self) -> HRESULT;
    fn i(&self) -> HRESULT;
    fn j(&self) -> HRESULT;
    fn activate_notification(&self, group: PCWSTR, item: PCWSTR, data: *const core::ffi::c_void) -> HRESULT;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activation {
    /// The sender heard the click. Smooth still needs to dismiss the toast.
    Told,
    /// Windows performed the action and owns removal.
    Invoked,
    /// No dispatch. It is safe to try the next route.
    Unavailable,
    /// Stale, cancelled, or the service may already have delivered the click. Never retry.
    Cancelled,
}

impl Note {
    fn addressable(&self) -> bool {
        self.id != 0 && !self.aumid.trim().is_empty() && !self.aumid.contains('\0')
    }

    fn same_record(&self, n: &Note) -> bool {
        self.id == n.id && self.aumid == n.aumid && self.at == n.at && self.title == n.title && self.body == n.body && self.click == n.click && self.source == n.source && self.asks == n.asks
    }

    /// The controller takes a pair of IDs. Even identical text from the same app is unambiguous.
    pub fn unique_in(&self, list: &[Note]) -> bool {
        let mut matching = list.iter().filter(|n| n.id == self.id && n.aumid == self.aumid);
        self.addressable() && matches!((matching.next(), matching.next()), (Some(n), None) if self.same_record(n))
    }

    /// A sender may replace or withdraw a toast before the next change reaches our UI.
    pub(super) fn current(&self, db: &Db, now: i64) -> Option<bool> {
        let rows = db.rows(c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime, n.\"Group\", coalesce(n.ExpiryTime, 0) FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Type = 'toast' AND n.Id = ?1", self.id.into())?;
        let [row] = rows.as_slice() else { return Some(false) };
        let [xml, sender, at, group, expiry] = row.as_slice() else { return None };
        let expires = expiry.parse::<i64>().ok()?;
        if sender != &self.aumid || expires != 0 && expires <= (now + EPOCH) * SECOND {
            return Some(false);
        }
        let n = decode(db, self.id, sender.clone(), at, xml, group, std::slice::from_ref(self));
        Some(self.same_record(&n) && app_action(xml).unwrap_or(false))
    }
}

// A rejected protocol also decodes to no Click. Only let Windows activate the sender's own
// action. Read the real root at click time, ignoring comments and any buttons inside it.
fn app_action(xml: &str) -> Result<bool> {
    let settings = XmlLoadSettings::new()?;
    settings.SetProhibitDtd(true)?;
    settings.SetResolveExternals(false)?;
    let document = XmlDocument::new()?;
    document.LoadXmlWithSettings(&HSTRING::from(xml), &settings)?;
    let root = document.DocumentElement()?;
    let kind = root.GetAttribute(h!("activationType"))?.to_string_lossy();
    Ok(root.TagName()? == "toast" && (kind.is_empty() || kind.eq_ignore_ascii_case("foreground") || kind.eq_ignore_ascii_case("background")))
}

fn outcome(status: HRESULT) -> Activation {
    match status {
        S_OK => Activation::Invoked,
        E_NOINTERFACE | E_NOTIMPL | E_ACCESSDENIED => Activation::Unavailable,
        // A timeout, a disconnected server or an ambiguous status must never launch a second time.
        _ => Activation::Cancelled,
    }
}

/// Run on a COM worker. Give the sender its own launch arguments before trying the stored toast.
pub fn activate(note: &Note, cancelled: &AtomicBool) -> Activation {
    if !note.addressable() {
        return Activation::Cancelled;
    }
    let current = || {
        let matches = database().and_then(|path| Db::open(&path)).and_then(|db| note.current(&db, crate::util::now()));
        matches == Some(true) && !cancelled.load(Relaxed)
    };
    let callback = |words: &str| {
        let Some(class) = crate::apps::listener(&note.aumid) else { return Activation::Unavailable };
        tell(&class, &note.aumid, words, current)
    };
    dispatch(note.click.as_ref(), note.asks, cancelled, callback, || original(note, current))
}

fn dispatch(click: Option<&Click>, asks: bool, cancelled: &AtomicBool, callback: impl FnOnce(&str) -> Activation, fallback: impl FnOnce() -> Activation) -> Activation {
    if cancelled.load(Relaxed) {
        return Activation::Cancelled;
    }
    match click {
        Some(Click::Open(_)) => return Activation::Cancelled, // Opened directly by the shell.
        Some(Click::Tell(words)) => {
            let result = callback(words);
            if result != Activation::Unavailable {
                return result;
            }
        }
        None => {}
    }
    if cancelled.load(Relaxed) {
        Activation::Cancelled
    } else if asks {
        Activation::Unavailable
    } else {
        fallback()
    }
}

/// Only Windows knows the body action of a toast without launch arguments.
fn original(note: &Note, current: impl FnOnce() -> bool) -> Activation {
    let controller: Result<INotificationController> = unsafe { CoCreateInstance(&CONTROLLER, None, CLSCTX_LOCAL_SERVER) };
    let Ok(controller) = controller else { return Activation::Unavailable };
    let group = HSTRING::from(&note.aumid);
    let item = HSTRING::from(note.id.to_string());
    if !current() {
        return Activation::Cancelled;
    }
    // The two strings live through the call. Null activation data selects the body, never a button.
    outcome(unsafe { controller.activate_notification(PCWSTR(group.as_ptr()), PCWSTR(item.as_ptr()), std::ptr::null()) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{E_FAIL, S_FALSE};

    #[test]
    fn protocol_links_stay_with_the_shell_even_when_it_rejects_them() {
        use smooth_core::toast::click;
        for address in ["search:query=a", "Search-MS:query=a", "ms-msdt:test", "file:///test", "shell:AppsFolder"] {
            let xml = format!("<toast activationType='protocol' launch='{address}'/>");
            assert_eq!(click(&xml), None, "{address}");
            assert!(!app_action(&xml).unwrap(), "{address}");
        }
        let link = "<toast activationType='protocol' launch='ms-settings:printers'/>";
        assert_eq!(click(link), Some(Click::Open("ms-settings:printers".into())));
        assert!(!app_action(link).unwrap());
    }

    #[test]
    fn only_the_senders_action_can_reach_the_controller() {
        for xml in ["<toast/>", "<toast activationType='Foreground'/>", "<toast activationType='background'/>", "<toast><actions><action activationType='protocol'/></actions></toast>"] {
            assert!(app_action(xml).unwrap(), "{xml}");
        }
        for xml in [
            "<toast activationType='system'/>",
            "<!-- <toast/> --><toast activationType='protocol'/>",
            "<toast launch='x' activationType='pr&#111;tocol'/>",
            "<other/>",
            "<toast",
            "<!DOCTYPE toast><toast/>",
        ] {
            assert!(!app_action(xml).unwrap_or(false), "{xml}");
        }
    }

    #[test]
    fn the_app_gets_its_words_first_and_only_a_missing_listener_uses_windows() {
        use Activation::*;
        let click = Click::Tell("chat=7".into());
        let cancelled = AtomicBool::new(false);
        for result in [Told, Cancelled, Unavailable] {
            let mut calls = vec![];
            let callback = |words: &str| {
                assert_eq!(words, "chat=7");
                calls.push("app");
                result
            };
            let mut tried = false;
            let action = dispatch(Some(&click), false, &cancelled, callback, || {
                tried = true;
                Invoked
            });
            assert_eq!(calls, ["app"]);
            assert_eq!(tried, result == Unavailable);
            assert_eq!(action, if tried { Invoked } else { result });
        }
    }

    #[test]
    fn only_an_ordinary_toast_without_words_needs_the_controller_directly() {
        use Activation::*;
        let cancelled = AtomicBool::new(false);
        let no_callback = |_: &str| panic!("unexpected callback");
        let no_controller = || panic!("unexpected controller");
        let no_launch = smooth_core::toast::click(r#"<toast><visual><binding template="ToastGeneric"/></visual><actions/></toast>"#);
        assert_eq!(dispatch(no_launch.as_ref(), false, &cancelled, no_callback, || Invoked), Invoked);
        assert_eq!(dispatch(None, true, &cancelled, no_callback, no_controller), Unavailable);
        assert_eq!(dispatch(Some(&Click::Open("chat://7".into())), false, &cancelled, no_callback, no_controller), Cancelled);
        let click = Click::Tell("chat=7".into());
        let late = |_: &str| {
            cancelled.store(true, Relaxed);
            Unavailable
        };
        assert_eq!(dispatch(Some(&click), false, &cancelled, late, no_controller), Cancelled);
        assert_eq!(dispatch(Some(&click), false, &cancelled, no_callback, no_controller), Cancelled);
    }

    #[test]
    fn ambiguous_dispatch_does_not_open_a_second_time() {
        assert_eq!(outcome(S_OK), Activation::Invoked);
        for hr in [E_ACCESSDENIED, E_NOINTERFACE, E_NOTIMPL] {
            assert_eq!(outcome(hr), Activation::Unavailable);
        }
        for hr in [E_FAIL, S_FALSE, HRESULT(0x800705b4u32 as i32)] {
            assert_eq!(outcome(hr), Activation::Cancelled);
        }
    }
}
