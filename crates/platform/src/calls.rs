//! Somebody is calling, who, and answering or declining as far as Windows and the program allow it.
//!
//! Two signs are used, and nothing else. A notification (handed in with `Cmd::Note`) that says it is a call, and a small
//! window of a calling program that holds both an accept and a decline button while that program plays a sound. Buttons
//! are pressed through UI Automation, the way a screen reader does it, and only where it is sure which is which. Nothing
//! of the programs is read but what is on the screen, nothing is kept, sent or written down. See "Calls" in `docs/DESIGN.md`.
//!
//! The cost: while off, nothing. While on, one out-of-context WinEvent hook for windows being shown (nothing is loaded
//! into other programs; Windows posts the event to a thread here, which throws nearly all of them away after a few cheap
//! questions). Once a second only while a call rings or such a window is being looked at.
//!
//! Brought over from Desktopsoftware by rafatahmed210907 (github.com/rafatahmed210907/desktopsoftware-claude, GPL-3.0).
use crate::audio::{controls, enumerator};
use crate::image::Pixels;
use crate::sqlite::Db;
use crate::util::{process_path, thread};
use crate::Post;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Somebody is calling.
#[derive(Clone, Debug, PartialEq)]
pub struct Ringing {
    /// For as long as it rings.
    pub id: u64,
    /// "Discord", "WhatsApp", "Teams", "Phone Link".
    pub app: String,
    /// Its application id or the path of its program, for the icon and to open it.
    pub source: String,
    /// Who calls, as the program says it.
    pub name: String,
    /// The picture of the caller, if there is one.
    pub face: Option<crate::image::Pixels>,
    /// What the two buttons can really do. Without `answer` the green one opens the program.
    pub answer: bool,
    pub decline: bool,
}
pub enum Cmd {
    /// Whether anybody wants to know.
    On(bool),
    /// A notification came: its application, title and lines, id and picture. The notch passes them on.
    Note {
        id: u32,
        aumid: String,
        title: String,
        body: String,
        face: Option<crate::image::Pixels>,
    },
    NoteGone(u32),
    Answer(u64),
    Decline(u64),
}

/// A program that calls.
struct Program {
    name: &'static str,
    /// Parts of its application id, in small letters.
    ids: &'static [&'static str],
    /// The file names of its program.
    exes: &'static [&'static str],
    /// A bare "Incoming call" from it is a call. Not so where it could just as well be what somebody wrote.
    plain: bool,
}
const PROGRAMS: &[Program] = &[
    Program { name: "Discord", ids: &["com.squirrel.discord"], exes: &["discord.exe", "discordcanary.exe", "discordptb.exe"], plain: false },
    Program { name: "WhatsApp", ids: &["whatsappdesktop"], exes: &["whatsapp.exe", "whatsapp.root.exe"], plain: false },
    Program { name: "Teams", ids: &["msteams", "com.squirrel.teams"], exes: &["ms-teams.exe", "teams.exe"], plain: true },
    Program { name: "Phone Link", ids: &["microsoft.yourphone"], exes: &["phoneexperiencehost.exe"], plain: true },
    Program { name: "Skype", ids: &["microsoft.skypeapp", "com.squirrel.skype"], exes: &["skype.exe"], plain: true },
    Program { name: "Telegram", ids: &["telegram"], exes: &["telegram.exe"], plain: false },
    Program { name: "Slack", ids: &["com.squirrel.slack", "slacktechnologies", ".slack_"], exes: &["slack.exe"], plain: false },
    Program { name: "Zoom", ids: &["zoom.us", "us.zoom", "zoom video"], exes: &["zoom.exe"], plain: true },
    Program { name: "Signal", ids: &["org.whispersystems.signal"], exes: &["signal.exe"], plain: false },
];

fn file(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or_default().to_lowercase()
}
/// By application id, which for some programs is the path of their file.
fn program_of(aumid: &str) -> Option<&'static Program> {
    let id = aumid.to_lowercase();
    let exe = file(aumid);
    PROGRAMS.iter().find(|p| p.ids.iter().any(|i| id.contains(i)) || p.exes.contains(&exe.as_str()))
}
fn program_at(path: &str) -> Option<&'static Program> {
    let exe = file(path);
    PROGRAMS.iter().find(|p| p.exes.contains(&exe.as_str()))
}

// What the words say. The 16 languages of the widgets: en cs de es fr hu it ja ko pl pt ru tr vi zh-cn zh-tw. These are
// the usual words for it, not taken from the programs, so a program may word it differently and then is not recognised.

/// "Incoming voice call", "incoming video call": nobody types that by chance.
const RINGS: &[&str] = &[
    "incoming voice call",
    "incoming video call",
    "příchozí hlasový hovor",
    "příchozí videohovor",
    "eingehender sprachanruf",
    "eingehender videoanruf",
    "llamada de voz entrante",
    "videollamada entrante",
    "appel vocal entrant",
    "appel vidéo entrant",
    "bejövő hanghívás",
    "bejövő videóhívás",
    "chiamata vocale in arrivo",
    "videochiamata in arrivo",
    "音声通話の着信",
    "ビデオ通話の着信",
    "음성 통화 수신",
    "영상 통화 수신",
    "przychodzące połączenie głosowe",
    "przychodzące połączenie wideo",
    "chamada de voz recebida",
    "chamada de vídeo recebida",
    "входящий голосовой звонок",
    "входящий видеозвонок",
    "gelen sesli arama",
    "gelen görüntülü arama",
    "cuộc gọi thoại đến",
    "cuộc gọi video đến",
    "语音通话来电",
    "视频通话来电",
    "語音通話來電",
    "視訊通話來電",
];
/// A bare "incoming call".
const PLAIN: &[&str] = &[
    "incoming call",
    "příchozí hovor",
    "eingehender anruf",
    "llamada entrante",
    "appel entrant",
    "bejövő hívás",
    "chiamata in arrivo",
    "着信",
    "着信中",
    "수신 전화",
    "전화 수신",
    "połączenie przychodzące",
    "przychodzące połączenie",
    "chamada recebida",
    "входящий звонок",
    "входящий вызов",
    "gelen arama",
    "cuộc gọi đến",
    "来电",
    "來電",
];
/// "Somebody is calling", with `{}` for who.
const CALLING: &[&str] = &[
    "{} is calling",
    "{} is calling you",
    "{} vám volá",
    "{} ruft an",
    "{} ruft dich an",
    "{} te está llamando",
    "{} vous appelle",
    "{} t'appelle",
    "{} hív",
    "{} ti sta chiamando",
    "{}さんから着信",
    "{}から着信",
    "{}님이 전화를 걸고 있습니다",
    "{} dzwoni",
    "{} está ligando",
    "{} está te ligando",
    "{} звонит вам",
    "{} arıyor",
    "{} đang gọi",
    "{}正在呼叫你",
    "{}正在呼叫您",
];

/// Without the dots at the end, in small letters.
fn bare(s: &str) -> String {
    s.trim().trim_end_matches(['.', '…', '!', '。', '！']).trim().to_lowercase()
}
/// Who is named in "… is calling".
fn caller_in(s: &str) -> Option<String> {
    let s = s.trim().trim_end_matches(['.', '…', '!', '。', '！']).trim();
    // The longest ending first, so that "you" does not end up in the name.
    let mut all: Vec<&str> = CALLING.to_vec();
    all.sort_by_key(|c| std::cmp::Reverse(c.len()));
    all.into_iter().find_map(|form| {
        let end = &form[2..];
        let at = s.len().checked_sub(end.len())?;
        let (name, tail) = (s.get(..at)?, s.get(at..)?);
        (tail.to_lowercase() == end && !name.trim().is_empty()).then(|| name.trim().to_string())
    })
}
fn is_phrase(s: &str, plain: bool) -> bool {
    let s = bare(s);
    RINGS.contains(&s.as_str()) || (plain && PLAIN.contains(&s.as_str()))
}

// What a notification holds.

#[derive(Debug, Default, PartialEq)]
struct Button {
    content: String,
    arguments: String,
    style: String,
    activation: String,
}
#[derive(Debug, Default, PartialEq)]
struct Toast {
    /// It says `scenario="incomingCall"`: the hardest sign there is.
    call: bool,
    buttons: Vec<Button>,
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}
/// The start of each tag of that name, up to its `>`.
fn tags<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("<{name}");
    let mut out = vec![];
    let mut rest = xml;
    while let Some(i) = rest.find(&open) {
        rest = &rest[i + open.len()..];
        if !rest.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/') {
            continue;
        }
        let mut quote = None;
        let end = rest.char_indices().find_map(|(i, c)| {
            match (quote, c) {
                (None, '>') => return Some(i),
                (None, '"' | '\'') => quote = Some(c),
                (Some(q), _) if q == c => quote = None,
                _ => {}
            }
            None
        });
        let Some(end) = end else { break };
        out.push(&rest[..end]);
        rest = &rest[end..];
    }
    out
}
fn attr(tag: &str, name: &str) -> String {
    let mut at = 0;
    while let Some(i) = tag.get(at..).and_then(|t| t.find(name)).map(|i| at + i) {
        at = i + name.len();
        if !tag[..i].ends_with(char::is_whitespace) {
            continue;
        }
        let Some(v) = tag[at..].trim_start().strip_prefix('=').map(str::trim_start) else { continue };
        let Some(q) = v.chars().next().filter(|c| matches!(c, '"' | '\'')) else { continue };
        if let Some(end) = v[1..].find(q) {
            return unescape(&v[1..1 + end]);
        }
    }
    String::new()
}
fn toast(xml: &str) -> Toast {
    Toast {
        call: tags(xml, "toast").first().is_some_and(|t| attr(t, "scenario").eq_ignore_ascii_case("incomingCall")),
        buttons: tags(xml, "action")
            .into_iter()
            .map(|t| Button { content: attr(t, "content"), arguments: attr(t, "arguments"), style: attr(t, "hint-buttonStyle"), activation: attr(t, "activationType") })
            .collect(),
    }
}
/// The original of a notification, from the list Windows itself keeps.
fn original(id: u32) -> Option<Toast> {
    let at = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db");
    let row = Db::open(&at)?.rows(c"SELECT Payload FROM Notification WHERE Id = ?1", id as i64)?.pop()?;
    row.first().map(|x| toast(x))
}

// Which button is which.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Answer,
    Decline,
}
const ACCEPT: &[&str] = &[
    "accept",
    "answer",
    "accept call",
    "answer call",
    "accept audio call",
    "accept with audio",
    "join call",
    "přijmout",
    "zvednout",
    "annehmen",
    "akzeptieren",
    "abheben",
    "aceptar",
    "contestar",
    "accepter",
    "répondre",
    "décrocher",
    "elfogadás",
    "fogadás",
    "accetta",
    "rispondi",
    "応答",
    "応答する",
    "承諾",
    "出る",
    "수락",
    "받기",
    "odbierz",
    "przyjmij",
    "zaakceptuj",
    "aceitar",
    "atender",
    "принять",
    "ответить",
    "kabul et",
    "yanıtla",
    "cevapla",
    "chấp nhận",
    "trả lời",
    "接听",
    "接受",
    "接聽",
];
const DECLINE: &[&str] = &[
    "decline",
    "reject",
    "decline call",
    "reject call",
    "odmítnout",
    "ablehnen",
    "rechazar",
    "refuser",
    "elutasítás",
    "rifiuta",
    "拒否",
    "拒否する",
    "辞退",
    "거절",
    "odrzuć",
    "recusar",
    "rejeitar",
    "отклонить",
    "reddet",
    "từ chối",
    "拒绝",
    "拒絕",
];
/// Answering must never turn a camera on.
const VIDEO: &[&str] = &["video", "vidéo", "vídeo", "wideo", "camera", "ビデオ", "영상", "видео", "görüntülü", "视频", "視訊"];

fn has_video(s: &str) -> bool {
    let s = s.to_lowercase();
    VIDEO.iter().any(|v| s.contains(v))
}
fn kind_by_name(label: &str) -> Option<Kind> {
    let l = bare(label);
    if ACCEPT.contains(&l.as_str()) {
        Some(Kind::Answer)
    } else if DECLINE.contains(&l.as_str()) {
        Some(Kind::Decline)
    } else {
        None
    }
}
/// By an automation id, or what a button passes back to its program.
fn kind_by_id(id: &str) -> Option<Kind> {
    let id = id.to_lowercase();
    let yes = id.contains("accept") || id.contains("answer");
    let no = id.contains("decline") || id.contains("reject") || id.contains("hangup");
    match (yes, no) {
        (true, false) => Some(Kind::Answer),
        (false, true) => Some(Kind::Decline),
        _ => None,
    }
}
/// What a button of a notification does. Signs that do not agree count for nothing, and so does "dismiss", which only
/// takes the notification away.
fn button_kind(b: &Button, call: bool) -> Option<Kind> {
    if b.activation.eq_ignore_ascii_case("system") || b.content.trim().is_empty() {
        return None;
    }
    let style = match b.style.to_lowercase().as_str() {
        "success" => Some(Kind::Answer),
        "critical" => Some(Kind::Decline),
        _ => None,
    };
    // "Join" only where the notification already says that it is a call.
    let join = (call && bare(&b.content) == "join").then_some(Kind::Answer);
    let mut found = [style, kind_by_id(&b.arguments), kind_by_name(&b.content).or(join)].into_iter().flatten();
    let first = found.next()?;
    let agreed = found.all(|k| k == first);
    let camera = first == Kind::Answer && (has_video(&b.content) || has_video(&b.arguments));
    (agreed && !camera).then_some(first)
}
/// The words on the one button of that kind; with two of a kind nobody knows which.
fn label(t: &Toast, kind: Kind) -> Option<&str> {
    let mut all = t.buttons.iter().filter(|b| button_kind(b, t.call) == Some(kind));
    let first = all.next()?;
    all.next().is_none().then_some(first.content.as_str())
}

/// Is this notification a call, and from whom?
fn recognise(aumid: &str, title: &str, body: &str, t: Option<&Toast>) -> Option<(&'static Program, String)> {
    let program = program_of(aumid)?;
    let (title, lines) = (title.trim(), body.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>());
    let whole = body.trim();
    let scenario = t.is_some_and(|t| t.call);
    // "Anna is calling", as a title on its own or as the words under her name.
    let named_title = caller_in(title).filter(|_| lines.len() <= 1);
    let named_body = caller_in(whole).filter(|n| n.to_lowercase() == title.to_lowercase());
    // A line of its own that only a call has. A message is the whole of what somebody wrote, so it must be all of it.
    let said = is_phrase(whole, program.plain) || (whole.is_empty() && is_phrase(title, program.plain));
    // Two buttons that answer and decline are also on invitations to meetings, so a word about a call is needed too.
    let pair = t.is_some_and(|t| label(t, Kind::Answer).is_some() && label(t, Kind::Decline).is_some()) && lines.iter().copied().chain([title]).any(|l| is_phrase(l, true));
    let named_alone = named_title.is_some() && (whole.is_empty() || is_phrase(whole, true));
    // "Incoming call" above the caller. There the title is the program's own, not the name of somebody who wrote.
    let headed = program.plain && lines.len() == 1 && is_phrase(title, true);
    if !(scenario || said || headed || pair || named_alone || named_body.is_some()) {
        return None;
    }
    let generic = |s: &str| s.is_empty() || is_phrase(s, true) || s.to_lowercase() == program.name.to_lowercase() || bare(s) == "microsoft teams";
    let name = named_title
        .or_else(|| (!generic(title)).then(|| title.to_string()))
        .or_else(|| lines.iter().find(|l| !generic(l)).map(|l| caller_in(l).unwrap_or_else(|| l.to_string())))
        .unwrap_or_else(|| program.name.to_string());
    Some((program, name))
}

// What is on the screen.

#[derive(Clone, Debug, Default)]
struct Element {
    button: bool,
    name: String,
    id: String,
}
/// The one button of that kind: by the words the notification gave it, else by its automation id, else by its name.
/// `None` when there is none, or more than one and so no way to be sure.
fn pick(all: &[Element], kind: Kind, words: Option<&str>) -> Option<usize> {
    let only = |f: &dyn Fn(&Element) -> bool| {
        let mut found = all.iter().enumerate().filter(|(_, e)| e.button && f(e));
        let first = found.next()?.0;
        Some(found.next().is_none().then_some(first))
    };
    let fits = |e: &Element| kind != Kind::Answer || !has_video(&e.name) && !has_video(&e.id);
    if let Some(w) = words {
        // The words are what the program itself wrote. No other button will do.
        return only(&|e| bare(&e.name) == bare(w)).flatten();
    }
    only(&|e| fits(e) && kind_by_id(&e.id) == Some(kind)).or_else(|| only(&|e| fits(e) && e.id != "DismissButton" && kind_by_name(&e.name) == Some(kind))).flatten()
}
/// Is it the notification of this call? Its caller has to be written on it.
fn shows(all: &[Element], who: &str) -> bool {
    let who = who.trim().to_lowercase();
    !who.is_empty() && all.iter().any(|e| !e.button && e.name.to_lowercase().contains(&who))
}
/// The size of a window that rings, in units at 100 %: more than a tooltip or a menu, less than a main window.
fn call_sized(w: i32, h: i32) -> bool {
    (240..=760).contains(&w) && (100..=640).contains(&h)
}
/// Who a call window belongs to, from its title and the words on it.
fn window_name(title: &str, all: &[Element], program: &str) -> String {
    if let Some(n) = all.iter().filter(|e| !e.button).find_map(|e| caller_in(&e.name)) {
        return n;
    }
    let t = title.split(['|', '—']).next().unwrap_or_default().trim();
    let t = caller_in(t).unwrap_or_else(|| t.to_string());
    let generic = t.is_empty() || is_phrase(&t, true) || [program, "Microsoft Teams", "Zoom Workplace"].iter().any(|g| g.eq_ignore_ascii_case(&t));
    if generic {
        program.to_string()
    } else {
        t
    }
}

/// How long a call may ring.
const LONGEST: Duration = Duration::from_secs(60);
/// Looks without the buttons before the notification counts as gone.
const MISSED: u8 = 3;
/// Whether the ringing is over.
fn over(age: Duration, note_gone: bool, window_gone: bool, talking: bool, missed: u8) -> bool {
    age >= LONGEST || note_gone || window_gone || talking || missed >= MISSED
}

// Asking Windows.

/// Does the program, or one it started such as a web view, record from a microphone or play something now?
fn uses(exes: &[&str], flow: EDataFlow) -> bool {
    let Ok(e) = enumerator() else { return false };
    let mut tree: HashMap<u32, (u32, String)> = HashMap::new();
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s, &mut p).is_ok();
        while ok {
            tree.insert(p.th32ProcessID, (p.th32ParentProcessID, crate::util::text(&p.szExeFile).to_lowercase()));
            ok = Process32NextW(s, &mut p).is_ok();
        }
        let _ = CloseHandle(s);
        let Ok(all) = e.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else { return false };
        for d in (0..all.GetCount().unwrap_or(0)).filter_map(|i| all.Item(i).ok()) {
            for (c, _, _) in controls(&d).unwrap_or_default() {
                if c.GetState() != Ok(AudioSessionStateActive) {
                    continue;
                }
                let Ok(mut pid) = c.GetProcessId() else { continue };
                // Numbers are used again, so not for ever.
                for _ in 0..6 {
                    let Some((parent, name)) = tree.get(&pid) else { break };
                    if exes.contains(&name.as_str()) {
                        return true;
                    }
                    pid = *parent;
                }
            }
        }
    }
    false
}

fn class(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
fn title(h: HWND) -> String {
    let mut b = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
fn exe_of(h: HWND) -> Option<String> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    process_path(pid)
}
fn on_screen(h: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        if !IsWindow(Some(h)).as_bool() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return false;
        }
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
    }
    cloaked == 0
}
/// Could this window be one that rings? Cheapest questions first: every window that comes up is asked.
fn candidate(h: HWND) -> Option<(&'static Program, String)> {
    unsafe {
        if h.is_invalid() || GetAncestor(h, GA_ROOT) != h || !IsWindowVisible(h).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).ok()?;
        let dpi = GetDpiForWindow(h).max(96) as i32;
        if !call_sized((r.right - r.left) * 96 / dpi, (r.bottom - r.top) * 96 / dpi) {
            return None;
        }
    }
    // Menus, tooltips.
    if matches!(class(h).as_str(), "#32768" | "tooltips_class32") {
        return None;
    }
    let exe = exe_of(h)?;
    Some((program_at(&exe)?, exe))
}

/// UI Automation, held only while something rings. A program that hangs is given up on quickly.
struct Screen {
    auto: IUIAutomation2,
    wanted: IUIAutomationCacheRequest,
    all: IUIAutomationCondition,
}
impl Screen {
    fn new() -> Option<Screen> {
        unsafe {
            let auto: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            auto.SetConnectionTimeout(1500).ok()?;
            auto.SetTransactionTimeout(1500).ok()?;
            let wanted = auto.CreateCacheRequest().ok()?;
            for p in [UIA_NamePropertyId, UIA_AutomationIdPropertyId, UIA_ControlTypePropertyId, UIA_IsOffscreenPropertyId] {
                wanted.AddProperty(p).ok()?;
            }
            let all = auto.CreateTrueCondition().ok()?;
            Some(Screen { auto, wanted, all })
        }
    }
    /// The buttons and words in a window that can be seen.
    fn read(&self, h: HWND) -> (Vec<Element>, Vec<IUIAutomationElement>) {
        let (mut about, mut held) = (vec![], vec![]);
        unsafe {
            let Ok(found) = self.auto.ElementFromHandle(h).and_then(|r| r.FindAllBuildCache(TreeScope_Subtree, &self.all, &self.wanted)) else { return (about, held) };
            for e in (0..found.Length().unwrap_or(0).min(600)).filter_map(|i| found.GetElement(i).ok()) {
                if e.CachedIsOffscreen().is_ok_and(|o| o.as_bool()) {
                    continue;
                }
                about.push(Element {
                    button: e.CachedControlType() == Ok(UIA_ButtonControlTypeId),
                    name: e.CachedName().map(|s| s.to_string()).unwrap_or_default(),
                    id: e.CachedAutomationId().map(|s| s.to_string()).unwrap_or_default(),
                });
                held.push(e);
            }
        }
        (about, held)
    }
}
fn press(e: &IUIAutomationElement) -> bool {
    unsafe { e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).and_then(|p| p.Invoke()).is_ok() }
}
/// The windows in which Windows shows notifications.
fn toast_hosts() -> Vec<HWND> {
    let mut out = vec![];
    let mut after = None;
    // Not found by `EnumWindows`, but by this.
    for _ in 0..64 {
        let Ok(h) = (unsafe { FindWindowExW(None, after, w!("Windows.UI.Core.CoreWindow"), None) }) else { break };
        if h.is_invalid() {
            break;
        }
        after = Some(h);
        if exe_of(h).is_some_and(|e| matches!(file(&e).as_str(), "shellexperiencehost.exe" | "shellhost.exe")) {
            out.push(h);
        }
    }
    out
}

/// The call that rings, and what is held of it.
struct Call {
    shown: Ringing,
    program: &'static Program,
    since: Instant,
    note: Option<u32>,
    /// The words of its notification's buttons.
    words: (Option<String>, Option<String>),
    /// The notification said it is a call, so it stays on the screen while it rings.
    stays: bool,
    window: Option<isize>,
    /// The program already recorded when it began, as in a voice chat, so that says nothing.
    was_talking: bool,
    seen: bool,
    missed: u8,
}
/// The buttons for it that are on the screen now.
fn buttons(s: &Screen, c: &Call) -> (Option<IUIAutomationElement>, Option<IUIAutomationElement>) {
    let found = |h: HWND, words: (Option<&str>, Option<&str>), must_show: Option<&str>| {
        let (about, held) = s.read(h);
        if must_show.is_some_and(|w| !shows(&about, w)) {
            return (None, None);
        }
        let of = |k, w| pick(&about, k, w).map(|i| held[i].clone());
        (of(Kind::Answer, words.0), of(Kind::Decline, words.1))
    };
    if let Some(h) = c.window.map(|h| HWND(h as _)).filter(|h| on_screen(*h)) {
        return found(h, (None, None), None);
    }
    if c.note.is_some() {
        // A button is only looked for by its name where the notification says nothing of its buttons and is a call.
        let words = (c.words.0.as_deref(), c.words.1.as_deref());
        if words.0.is_some() || words.1.is_some() || c.stays {
            for h in toast_hosts() {
                let (a, d) = found(h, words, Some(&c.shown.name));
                if a.is_some() || d.is_some() {
                    return (a, d);
                }
            }
        }
    }
    (None, None)
}

enum Msg {
    Cmd(Cmd),
    /// A window came up.
    Shown(isize),
    Stop,
}

thread_local!(static HEARD: RefCell<Option<Sender<Msg>>> = const { RefCell::new(None) });
unsafe extern "system" fn shown(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 && child == 0 && candidate(h).is_some() {
        HEARD.with_borrow(|s| {
            if let Some(s) = s {
                let _ = s.send(Msg::Shown(h.0 as isize));
            }
        });
    }
}
/// The thread that hears of new windows, stopped when this goes.
struct Ear(u32);
impl Ear {
    fn new(tx: Sender<Msg>) -> Option<Ear> {
        let (ready, wait) = channel();
        thread("calls-windows", move || unsafe {
            let mut m = MSG::default();
            // Makes the queue, so that it can be told to stop.
            let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
            HEARD.set(Some(tx));
            let hook = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(shown), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            let _ = ready.send(GetCurrentThreadId());
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
            let _ = UnhookWinEvent(hook);
        });
        wait.recv_timeout(Duration::from_secs(2)).ok().map(Ear)
    }
}
impl Drop for Ear {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

struct Calls {
    post: Post<Option<Ringing>>,
    call: Option<Call>,
    screen: Option<Screen>,
    /// Windows still to be looked at, and how often that has been done.
    look: Vec<(isize, u8)>,
    next_id: u64,
}
impl Calls {
    fn end(&mut self) {
        if self.call.take().is_some() {
            (self.post)(None);
        }
    }
    fn begin(&mut self, program: &'static Program, source: String, name: String) -> &mut Call {
        self.next_id += 1;
        self.call.insert(Call {
            shown: Ringing { id: self.next_id, app: program.name.into(), source, name, face: None, answer: false, decline: false },
            program,
            since: Instant::now(),
            note: None,
            words: (None, None),
            stays: false,
            window: None,
            was_talking: uses(program.exes, eCapture),
            seen: false,
            missed: 0,
        })
    }
    /// What the two buttons can do, by whether they are there now.
    fn probe(&mut self) {
        if self.screen.is_none() {
            self.screen = Screen::new();
        }
        let (Some(s), Some(c)) = (&self.screen, &mut self.call) else { return };
        let (a, d) = buttons(s, c);
        let (a, d) = (a.is_some(), d.is_some());
        if a || d {
            (c.seen, c.missed) = (true, 0);
        } else if c.seen && c.stays && c.window.is_none() {
            c.missed += 1;
            // Kept as they were until it counts as gone.
            return;
        }
        if (a, d) != (c.shown.answer, c.shown.decline) {
            (c.shown.answer, c.shown.decline) = (a, d);
            (self.post)(Some(c.shown.clone()));
        }
    }
    fn note(&mut self, id: u32, aumid: String, title: &str, body: &str, face: Option<Pixels>) {
        // Only the programs that call are looked up in the list of Windows.
        if program_of(&aumid).is_none() {
            return;
        }
        let t = original(id);
        let Some((program, name)) = recognise(&aumid, title, body, t.as_ref()) else { return };
        let words = t.as_ref().map(|t| (label(t, Kind::Answer).map(String::from), label(t, Kind::Decline).map(String::from))).unwrap_or_default();
        let stays = t.is_some_and(|t| t.call);
        // One at a time. The same call may come as a window and as a notification.
        if self.call.as_ref().is_some_and(|c| c.program.name != program.name || c.note.is_some()) {
            return;
        }
        let post = self.post.clone();
        let c = match &mut self.call {
            Some(c) => c,
            None => self.begin(program, aumid, name.clone()),
        };
        (c.note, c.words, c.stays, c.shown.face) = (Some(id), words, stays, face);
        c.shown.name = name;
        // Told at once, the buttons may take a moment.
        post(Some(c.shown.clone()));
        self.probe();
    }
    /// A window of a calling program came up: does it ring?
    fn window(&mut self, h: isize) -> bool {
        let w = HWND(h as _);
        if !on_screen(w) {
            return true;
        }
        let Some((program, exe)) = candidate(w) else { return true };
        if self.call.as_ref().is_some_and(|c| c.program.name != program.name || c.window.is_some()) {
            return true;
        }
        // Without a ringtone the program is not even asked what its window holds, which would cost it something.
        if self.call.is_none() && !uses(program.exes, eRender) {
            return false;
        }
        if self.screen.is_none() {
            self.screen = Screen::new();
        }
        let Some(s) = &self.screen else { return true };
        let (about, _) = s.read(w);
        // Both, or it is not a window that rings: a running or an outgoing call has nothing to accept.
        if pick(&about, Kind::Answer, None).is_none() || pick(&about, Kind::Decline, None).is_none() {
            return false;
        }
        let name = window_name(&title(w), &about, program.name);
        let c = match &mut self.call {
            Some(c) => c,
            None => self.begin(program, exe, name),
        };
        c.window = Some(h);
        (c.shown.answer, c.shown.decline) = (true, true);
        let shown = c.shown.clone();
        (self.post)(Some(shown));
        true
    }
    fn tick(&mut self) {
        let look = std::mem::take(&mut self.look);
        for (h, tries) in look {
            // A program builds what it tells about itself only when asked, so it gets a few goes.
            if !self.window(h) && tries < 3 {
                self.look.push((h, tries + 1));
            }
        }
        if let Some(c) = &self.call {
            let window_gone = c.window.is_some_and(|h| !on_screen(HWND(h as _)));
            let talking = !c.was_talking && uses(c.program.exes, eCapture);
            if over(c.since.elapsed(), false, window_gone, talking, c.missed) {
                self.end();
            } else if c.window.is_none() {
                self.probe();
            }
        }
        if self.call.is_none() && self.look.is_empty() {
            self.screen = None;
        }
    }
    fn answer(&mut self, id: u64, kind: Kind) {
        let Some(c) = self.call.as_ref().filter(|c| c.shown.id == id) else { return };
        let can = if kind == Kind::Answer { c.shown.answer } else { c.shown.decline };
        if !can {
            // Declined here only: it stops being shown.
            if kind == Kind::Decline {
                self.end();
            }
            return;
        }
        if self.screen.is_none() {
            self.screen = Screen::new();
        }
        // Looked for again: what was there a moment ago may have moved.
        let found = self.screen.as_ref().map(|s| buttons(s, c)).unwrap_or_default();
        let button = if kind == Kind::Answer { found.0 } else { found.1 };
        if button.is_some_and(|b| press(&b)) {
            self.end();
        } else if let Some(c) = &mut self.call {
            match kind {
                Kind::Answer => c.shown.answer = false,
                Kind::Decline => c.shown.decline = false,
            }
            (self.post)(Some(c.shown.clone()));
        }
    }
}

/// Runs until the sender is dropped.
pub fn start(post: Post<Option<Ringing>>) -> Sender<Cmd> {
    let (tx, rx) = channel::<Cmd>();
    let (inner, msgs) = channel();
    let from_outside = inner.clone();
    thread("calls-commands", move || {
        while let Ok(c) = rx.recv() {
            if from_outside.send(Msg::Cmd(c)).is_err() {
                return;
            }
        }
        let _ = from_outside.send(Msg::Stop);
    });
    thread("calls", move || {
        let mut calls = Calls { post, call: None, screen: None, look: vec![], next_id: 0 };
        let mut ear: Option<Ear> = None;
        let (mut due, mut on) = (None::<Instant>, false);
        loop {
            // With nothing ringing this sleeps until it is told something.
            let busy = calls.call.is_some() || !calls.look.is_empty();
            due = busy.then(|| due.unwrap_or_else(|| Instant::now() + Duration::from_secs(1)));
            let msg = match due {
                Some(d) => match msgs.recv_timeout(d.saturating_duration_since(Instant::now())) {
                    Ok(m) => Some(m),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(_) => break,
                },
                None => match msgs.recv() {
                    Ok(m) => Some(m),
                    Err(_) => break,
                },
            };
            match msg {
                Some(Msg::Cmd(Cmd::On(true))) => {
                    on = true;
                    // Without the hook, notifications still tell.
                    if ear.is_none() {
                        ear = Ear::new(inner.clone());
                    }
                }
                Some(Msg::Cmd(Cmd::On(false))) => {
                    (on, ear) = (false, None);
                    calls.look.clear();
                    calls.end();
                    calls.screen = None;
                }
                // Everything else only while somebody wants to know.
                _ if !on && !matches!(msg, Some(Msg::Stop)) => {}
                Some(Msg::Cmd(Cmd::Note { id, aumid, title, body, face })) => calls.note(id, aumid, &title, &body, face),
                Some(Msg::Cmd(Cmd::NoteGone(id))) => {
                    if calls.call.as_ref().is_some_and(|c| c.note == Some(id)) {
                        calls.end();
                    }
                }
                Some(Msg::Cmd(Cmd::Answer(id))) => calls.answer(id, Kind::Answer),
                Some(Msg::Cmd(Cmd::Decline(id))) => calls.answer(id, Kind::Decline),
                Some(Msg::Shown(h)) => {
                    if calls.look.len() < 8 && !calls.look.iter().any(|l| l.0 == h) {
                        calls.look.push((h, 0));
                    }
                }
                Some(Msg::Stop) => break,
                None => {
                    due = None;
                    calls.tick();
                }
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISCORD: &str = "com.squirrel.Discord.Discord";
    const WHATSAPP: &str = "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App";
    const TEAMS: &str = "MSTeams_8wekyb3d8bbwe!MSTeams";
    const PHONE: &str = "Microsoft.YourPhone_8wekyb3d8bbwe!App";
    const SIGNAL: &str = "org.whispersystems.signal-desktop";

    fn call(aumid: &str, title: &str, body: &str) -> Option<(&'static str, String)> {
        recognise(aumid, title, body, None).map(|(p, n)| (p.name, n))
    }
    fn button(content: &str, arguments: &str, style: &str) -> Button {
        Button { content: content.into(), arguments: arguments.into(), style: style.into(), activation: String::new() }
    }
    fn element(button: bool, name: &str, id: &str) -> Element {
        Element { button, name: name.into(), id: id.into() }
    }

    #[test]
    fn programs_are_known() {
        for (id, name) in [
            (DISCORD, "Discord"),
            (WHATSAPP, "WhatsApp"),
            (TEAMS, "Teams"),
            (PHONE, "Phone Link"),
            (SIGNAL, "Signal"),
            ("TelegramMessengerLLP.TelegramDesktop_t4vj0pshhgkwm!t", "Telegram"),
            ("com.squirrel.slack.slack", "Slack"),
            (r"C:\x\Zoom\bin\Zoom.exe", "Zoom"),
        ] {
            assert_eq!(program_of(id).map(|p| p.name), Some(name), "{id}");
        }
        assert!(program_of("Chrome").is_none() && program_of("").is_none() && program_of("Microsoft.WindowsAlarms_8wekyb3d8bbwe!App").is_none());
        assert_eq!(program_at(r"C:\x\app-1.0\Discord.exe").map(|p| p.name), Some("Discord"));
    }

    #[test]
    fn calls_are_recognised_by_their_words() {
        let is = |p: &'static str, n: &str| Some((p, n.to_string()));
        assert_eq!(call(SIGNAL, "Mira Example", "Incoming voice call..."), is("Signal", "Mira Example"));
        assert_eq!(call(WHATSAPP, "Mira Example", "Incoming video call"), is("WhatsApp", "Mira Example"));
        assert_eq!(call(DISCORD, "Mira Example", "Mira Example is calling you."), is("Discord", "Mira Example"));
        assert_eq!(call(PHONE, "+00 000 000", "Incoming call"), is("Phone Link", "+00 000 000"));
        assert_eq!(call(PHONE, "Incoming call", "Mira Example"), is("Phone Link", "Mira Example"));
        assert_eq!(call(TEAMS, "Mira Example is calling you", ""), is("Teams", "Mira Example"));
        assert_eq!(call(TEAMS, "Jan Przykład", "Połączenie przychodzące"), is("Teams", "Jan Przykład"));
        assert_eq!(call(SIGNAL, "Ola", "Eingehender Sprachanruf …"), is("Signal", "Ola"));
        assert_eq!(call(PHONE, "王小明", "來電"), is("Phone Link", "王小明"));
        assert_eq!(call(TEAMS, "Kim dzwoni", "Incoming call"), is("Teams", "Kim"));
    }

    #[test]
    fn a_message_does_not_become_a_call() {
        for (app, title, body) in [
            (DISCORD, "Mira", "is calling"),
            (DISCORD, "Mira", "is calling you"),
            (DISCORD, "Mira", "Kim is calling"),
            (DISCORD, "Mira", "incoming call"),
            (DISCORD, "Mira", "my mum is calling, brb"),
            (DISCORD, "Mira (#general, Club)", "Kim: incoming video call"),
            (WHATSAPP, "Mira", "Missed voice call"),
            (WHATSAPP, "Mira", "was that an incoming video call?"),
            (TEAMS, "Mira", "Incoming call\nfrom the customer at noon"),
            (TEAMS, "Mira", ""),
            (PHONE, "Messages", "Call me"),
            // Not a program that calls.
            ("Microsoft.WindowsStore_8wekyb3d8bbwe!App", "Mira", "Incoming voice call"),
        ] {
            assert_eq!(call(app, title, body), None, "{title}: {body}");
        }
    }

    #[test]
    fn a_notification_that_says_it_is_a_call_is_one() {
        let x = r#"<toast scenario='incomingCall' launch="a>b"><visual><binding template="ToastGeneric"><text>Mira &amp; Kim</text></binding></visual>
            <actions><action content="Video" arguments="action=acceptVideo" hint-buttonStyle="Success"/><action content="Audio" arguments="action=acceptAudio"/>
            <action content="Decline" arguments="action=decline&amp;id=1" hint-buttonStyle="Critical"/><action activationType="system" arguments="dismiss" content=""/></actions></toast>"#;
        let t = toast(x);
        assert!(t.call);
        assert_eq!(t.buttons.len(), 4);
        assert_eq!(t.buttons[2].arguments, "action=decline&id=1");
        assert_eq!((label(&t, Kind::Answer), label(&t, Kind::Decline)), (Some("Audio"), Some("Decline")));
        assert_eq!(recognise(TEAMS, "Mira & Kim", "Sales", Some(&t)).map(|r| r.1), Some("Mira & Kim".into()));
        for x in ["", "<toast", "<toast><actions><action", "<toasts scenario=\"incomingCall\"/>", "<toast scenario=\"reminder\"/>", "<toast scenario=>", "<toast a=\"ą"] {
            assert!(!toast(x).call, "{x}");
        }
    }

    #[test]
    fn an_invitation_to_a_meeting_is_no_call() {
        let t = Toast { call: false, buttons: vec![button("Accept", "rsvp=accept", ""), button("Decline", "rsvp=decline", "")] };
        assert!(recognise(TEAMS, "Weekly meeting", "Mira invited you", Some(&t)).is_none());
        assert!(recognise(TEAMS, "Mira", "Incoming call\nSales", Some(&t)).is_some());
    }

    #[test]
    fn buttons_are_told_apart() {
        let yes = Some(Kind::Answer);
        let no = Some(Kind::Decline);
        assert_eq!(button_kind(&button("Odbierz", "a=1", ""), false), yes);
        assert_eq!(button_kind(&button("拒绝", "a=2", ""), false), no);
        assert_eq!(button_kind(&button("Ok", "type=answer", "Success"), false), yes);
        assert_eq!(button_kind(&button("Join", "x", ""), true), yes);
        assert_eq!(button_kind(&button("Join", "x", ""), false), None);
        // Signs against each other, a camera, only taking it away.
        assert_eq!(button_kind(&button("Accept", "decline", ""), false), None);
        assert_eq!(button_kind(&button("Accept with video", "accept", "Success"), false), None);
        assert_eq!(button_kind(&Button { content: "Dismiss".into(), arguments: "dismiss".into(), style: String::new(), activation: "system".into() }, true), None);
        assert_eq!(button_kind(&button("Reply", "reply", ""), true), None);
        let two = Toast { call: true, buttons: vec![button("Accept", "a", ""), button("Answer", "b", "")] };
        assert_eq!(label(&two, Kind::Answer), None);
    }

    #[test]
    fn only_a_sure_button_is_pressed() {
        let toast = [element(false, "Mira Example", "SenderName"), element(true, "Accept", "VerbButton"), element(true, "Decline", "VerbButton"), element(true, "Dismiss", "DismissButton")];
        assert_eq!(pick(&toast, Kind::Answer, Some("Accept")), Some(1));
        assert_eq!(pick(&toast, Kind::Decline, Some("Decline")), Some(2));
        assert_eq!(pick(&toast, Kind::Answer, Some("Pick up")), None);
        assert_eq!(pick(&toast, Kind::Decline, None), Some(2));
        assert!(shows(&toast, "mira example") && !shows(&toast, "Kim") && !shows(&toast, "") && !shows(&toast, "Accept"));
        let window = [element(true, "x", "calling-accept-video"), element(true, "y", "calling-accept-audio"), element(true, "z", "calling-decline")];
        assert_eq!((pick(&window, Kind::Answer, None), pick(&window, Kind::Decline, None)), (Some(1), Some(2)));
        // Two that could be it, or words that are no button.
        let two = [element(true, "Accept", ""), element(true, "Answer", "")];
        assert_eq!(pick(&two, Kind::Answer, None), None);
        assert_eq!(pick(&[element(false, "Accept", "")], Kind::Answer, None), None);
        assert_eq!(pick(&[element(true, "Accept cookies", "")], Kind::Answer, None), None);
    }

    #[test]
    fn a_call_window_has_its_size_and_a_name() {
        assert!(call_sized(360, 200) && call_sized(300, 500));
        assert!(!call_sized(1280, 720) && !call_sized(200, 40) && !call_sized(240, 80));
        assert_eq!(window_name("Mira Example", &[], "Telegram"), "Mira Example");
        assert_eq!(window_name("Mira Example | Microsoft Teams", &[], "Teams"), "Mira Example");
        assert_eq!(window_name("Microsoft Teams", &[element(false, "Kim is calling you", "")], "Teams"), "Kim");
        assert_eq!(window_name("Microsoft Teams", &[], "Teams"), "Teams");
    }

    #[test]
    fn ringing_ends() {
        let s = Duration::from_secs;
        assert!(!over(s(5), false, false, false, 2));
        assert!(over(s(60), false, false, false, 0) && over(s(1), true, false, false, 0) && over(s(1), false, true, false, 0));
        assert!(over(s(1), false, false, true, 0) && over(s(1), false, false, false, MISSED));
    }

    #[test]
    #[ignore = "reads the real desktop: prints what would be recognised now. Run while a call rings, with --ignored --nocapture"]
    fn dry_run() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let screen = Screen::new().expect("UI Automation");
        let hosts = toast_hosts();
        println!("windows that show notifications: {}", hosts.len());
        for h in hosts {
            for e in screen.read(h).0.iter().filter(|e| e.button) {
                println!("  button \"{}\" id \"{}\" kind {:?}", e.name, e.id, kind_by_id(&e.id).or_else(|| kind_by_name(&e.name)));
            }
        }
        unsafe extern "system" fn add(h: HWND, l: LPARAM) -> windows::core::BOOL {
            unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
            true.into()
        }
        let mut all: Vec<HWND> = vec![];
        unsafe {
            let _ = EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize));
        }
        for h in all {
            let Some((program, _)) = candidate(h).filter(|_| on_screen(h)) else { continue };
            let rings = uses(program.exes, eRender);
            println!("{}: a window of call size, class {}, plays sound: {rings}", program.name, class(h));
            if rings {
                let about = screen.read(h).0;
                println!("  accept: {}, decline: {}", pick(&about, Kind::Answer, None).is_some(), pick(&about, Kind::Decline, None).is_some());
            }
        }
    }

    #[test]
    #[ignore = "installs a WinEvent hook on the real desktop for a moment"]
    fn starts_and_stops() {
        let tx = start(std::sync::Arc::new(|_| {}));
        tx.send(Cmd::On(true)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        tx.send(Cmd::On(false)).unwrap();
        drop(tx);
    }
}
