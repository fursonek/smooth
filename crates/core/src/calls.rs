//! Is somebody on a call? Windows only tells which programs listen to the microphone; a game does too.
use std::time::{Duration, Instant};

/// File names without the ending, in small letters. Not Discord: it shows by itself that somebody is in a channel, for hours.
const TALKERS: [&str; 38] = [
    "telegram",
    "ayugram",
    "unigram",
    "whatsapp",
    "whatsapp.root",
    "viber",
    "signal",
    "skype",
    "zoom",
    "teams",
    "ms-teams",
    "ms-teams_modulehost",
    "slack",
    "webex",
    "ciscocollabhost",
    "gotomeeting",
    "ringcentral",
    "element",
    "facetime",
    "linphone",
    "microsip",
    "zoiper5",
    "3cxdesktopapp",
    "vk",
    "vk calls",
    "vk teams",
    "vkteams",
    "max",
    "telemost",
    "yandextelemost",
    "yandex.telemost",
    "trueconf",
    "sberjazz",
    "jazz",
    "ktalk",
    "толк",
    "dion",
    "mattermost",
];
/// Many meetings are held on a website.
const BROWSERS: [&str; 11] = ["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "browser", "comet", "arc", "zen", "librewolf"];
/// A device is changed, or the connection comes back: still the same call.
const GAP: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    /// The path of the program.
    pub exe: String,
    pub since: Instant,
    ended: Option<Instant>,
}
impl Call {
    pub fn on(&self) -> bool {
        self.ended.is_none()
    }
}

fn stem(exe: &str) -> String {
    let name = exe.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_string()
}
/// Can this program ring?
pub fn talks(exe: &str) -> bool {
    TALKERS.contains(&stem(exe).as_str())
}
/// What is written on the button that takes a call, in the languages of these programs.
pub fn answers(button: &str) -> bool {
    const WORDS: [&str; 21] = [
        "accept",
        "answer",
        "принять",
        "ответить",
        "прийняти",
        "annehmen",
        "accepter",
        "répondre",
        "aceptar",
        "accetta",
        "rispondi",
        "odbierz",
        "akceptuj",
        "aceitar",
        "přijmout",
        "elfogadás",
        "kabul et",
        "chấp nhận",
        "応答",
        "수락",
        "接听",
    ];
    WORDS.contains(&button.trim().to_lowercase().as_str())
}
pub fn declines(button: &str) -> bool {
    const WORDS: [&str; 17] =
        ["decline", "reject", "отклонить", "відхилити", "ablehnen", "refuser", "rechazar", "rifiuta", "odrzuć", "recusar", "rejeitar", "odmítnout", "elutasítás", "reddet", "từ chối", "拒否", "거절"];
    WORDS.contains(&button.trim().to_lowercase().as_str())
}
/// The program with the call among those that listen.
fn caller(listening: &[String]) -> Option<&String> {
    let find = |names: &[&str]| listening.iter().find(|e| names.contains(&stem(e).as_str()));
    find(&TALKERS).or_else(|| find(&BROWSERS))
}
/// What has become of the call now that other programs listen.
pub fn next(last: Option<Call>, listening: &[String], now: Instant) -> Option<Call> {
    let Some(exe) = caller(listening) else {
        return last.map(|c| Call { ended: c.ended.or(Some(now)), ..c });
    };
    let since = match last {
        Some(c) if c.exe == *exe && c.ended.is_none_or(|t| now - t < GAP) => c.since,
        _ => now,
    };
    Some(Call { exe: exe.clone(), since, ended: None })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn list(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }
    #[test]
    fn games_are_no_calls() {
        let t = Instant::now();
        assert_eq!(next(None, &list(&[r"D:\Games\cs2.exe", r"C:\b\Discord.exe"]), t), None);
        let c = next(None, &list(&[r"D:\Games\cs2.exe", r"C:\Users\me\Telegram Desktop\Telegram.exe"]), t).unwrap();
        assert!(c.on() && c.exe.ends_with("Telegram.exe"));
    }
    #[test]
    fn the_buttons_of_a_call() {
        assert!(answers("Принять") && answers(" Accept ") && declines("Отклонить") && declines("Decline"));
        for other in ["Mute", "End Call", "Завершить", "", "Accept all"] {
            assert!(!answers(other) && !declines(other), "{other}");
        }
        assert!(talks(r"C:\\x\\Telegram.exe") && !talks(r"C:\\x\\chrome.exe"));
    }
    #[test]
    fn a_messenger_comes_before_a_browser() {
        let v = list(&[r"C:\a\chrome.exe", r"C:\b\Zoom.exe"]);
        assert_eq!(caller(&v), Some(&v[1]));
        assert_eq!(caller(&v[..1]), Some(&v[0]));
    }
    #[test]
    fn a_short_gap_is_the_same_call() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let v = list(&[r"C:\b\Zoom.exe"]);
        let c = next(None, &v, t);
        let gone = next(c, &[], at(60));
        assert!(!gone.as_ref().unwrap().on());
        assert_eq!(next(gone.clone(), &v, at(70)).unwrap().since, t);
        let still = next(gone, &[], at(75));
        assert_eq!(next(still, &v, at(90)).unwrap().since, at(90), "counted from the end of the call");
    }
}
