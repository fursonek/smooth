//! Who is in the call with us, as the Discord app on this computer tells it: what it is asked, and what its answers mean. Only what the
//! bar shows is taken from them, and nothing of it is written down.
use serde_json::{json, Value};

/// What the user is asked to allow. It lets us see calls and mute the user, but not others, and not read messages.
pub const SCOPES: [&str; 3] = ["rpc", "rpc.voice.read", "rpc.voice.write"];
/// To share the screen. Discord does not write about it, and may not give it to everybody.
pub const STREAM: [&str; 2] = ["rpc.screenshare.read", "rpc.screenshare.write"];

/// What somebody wants done in their call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    /// Mute the microphone, or no longer.
    Mute,
    /// Hear nobody, or hear them again.
    Deafen,
    /// Share the screen, or stop that.
    Stream,
    Leave,
}
impl Wish {
    pub const ALL: [(Wish, &str); 4] = [(Wish::Mute, "mute"), (Wish::Deafen, "deafen"), (Wish::Stream, "stream"), (Wish::Leave, "leave")];
    pub fn read(s: &str) -> Option<Wish> {
        Self::ALL.iter().find(|w| w.1 == s).map(|w| w.0)
    }
    pub fn word(self) -> &'static str {
        Self::ALL.iter().find(|w| w.0 == self).map_or("", |w| w.1)
    }
    /// What Discord is told for it: the command and what belongs to it. `muted` and `deaf`: how it is now.
    pub fn order(self, (muted, deaf): (bool, bool)) -> (&'static str, Value) {
        match self {
            // Whoever hears nobody is muted too, and wants both back.
            Wish::Mute if deaf => ("SET_VOICE_SETTINGS", json!({ "mute": false, "deaf": false })),
            Wish::Mute => ("SET_VOICE_SETTINGS", json!({ "mute": !muted })),
            Wish::Deafen => ("SET_VOICE_SETTINGS", json!({ "deaf": !deaf })),
            // Without a program Discord asks what to share.
            Wish::Stream => ("TOGGLE_SCREENSHARE", json!({})),
            Wish::Leave => ("SELECT_VOICE_CHANNEL", json!({ "channel_id": null })),
        }
    }
}
/// What is heard about a call while we are in it.
const ABOUT: [&str; 5] = ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE", "SPEAKING_START", "SPEAKING_STOP"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// The name of the picture; empty without one.
    pub face: String,
    pub muted: bool,
    pub deaf: bool,
    pub talks: bool,
}
impl Person {
    fn read(v: &Value) -> Option<Person> {
        let (u, s) = (&v["user"], &v["voice_state"]);
        let id = number(&u["id"])?;
        let word = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(|s| s.chars().filter(|c| !c.is_control()).take(80).collect::<String>());
        let on = |keys: &[&str]| keys.iter().any(|k| s[*k] == true);
        let name = word(&v["nick"]).or_else(|| word(&u["global_name"])).or_else(|| word(&u["username"])).unwrap_or_else(|| "Somebody".into());
        // It becomes part of an address and of a file name.
        let face = u["avatar"].as_str().filter(|a| a.len() < 80 && a.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).unwrap_or_default().to_string();
        let deaf = on(&["deaf", "self_deaf"]);
        Some(Person { id, name, face, muted: deaf || on(&["mute", "self_mute", "suppress"]), deaf, talks: false })
    }
    /// Where the picture is.
    pub fn picture(&self) -> Option<String> {
        (!self.face.is_empty()).then(|| format!("https://cdn.discordapp.com/avatars/{}/{}.png?size=64", self.id, self.face))
    }
}
fn number(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty() && s.len() < 24 && s.bytes().all(|b| b.is_ascii_digit())).map(str::to_string)
}
/// The number of an application, as somebody may have copied it.
pub fn app(s: &str) -> Option<String> {
    let s = s.trim();
    (s.len() >= 15).then(|| number(&json!(s))).flatten()
}

/// Bytes as Discord wants them: base64 for addresses.
pub fn letters(b: &[u8]) -> String {
    const ALL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    b.chunks(3)
        .flat_map(|c| {
            let n = c.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - c.len()));
            (0..=c.len()).map(move |i| ALL[(n >> (18 - 6 * i)) as usize & 63] as char)
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Call {
    /// What the channel is called; empty in a call with friends.
    pub name: String,
    pub people: Vec<Person>,
    /// Which of them is the user.
    pub me: String,
    /// The user shares their screen.
    pub streams: bool,
}
impl Call {
    /// Whether the user is muted, and whether they hear nobody.
    pub fn stands(&self) -> (bool, bool) {
        self.people.iter().find(|p| p.id == self.me).map_or((false, false), |p| (p.muted, p.deaf))
    }
}

/// What a message has led to.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    Nothing,
    /// We may ask now.
    In,
    /// What we have to show for ourselves is not good any more.
    Out,
    /// Somebody came, left, talks or is silent.
    Changed,
}

/// The side of the talk that is ours.
#[derive(Default)]
pub struct Talk {
    /// The channel that is listened to.
    at: Option<String>,
    pub call: Option<Call>,
    me: String,
    streams: bool,
    count: u32,
}
impl Talk {
    fn say(&mut self, cmd: &str, evt: Option<&str>, args: Value) -> Value {
        self.count += 1;
        let mut v = json!({ "cmd": cmd, "args": args, "nonce": self.count.to_string() });
        if let Some(e) = evt {
            v["evt"] = e.into();
        }
        v
    }
    /// Asks the user, in a window of Discord.
    pub fn may_we(&mut self, app: &str, challenge: &str, scopes: &[&str]) -> Value {
        self.say("AUTHORIZE", None, json!({ "client_id": app, "response_type": "code", "scopes": scopes, "code_challenge": challenge, "code_challenge_method": "S256" }))
    }
    pub fn here_we_are(&mut self, token: &str) -> Value {
        self.say("AUTHENTICATE", None, json!({ "access_token": token }))
    }
    fn who(&mut self) -> Value {
        self.say("GET_SELECTED_VOICE_CHANNEL", None, json!({}))
    }
    /// Listens to another channel. Who is in it is asked only after that, so that nobody is missed in between.
    fn go_to(&mut self, to: Option<String>, out: &mut Vec<Value>) {
        if self.at == to {
            return;
        }
        for (cmd, id) in [("UNSUBSCRIBE", self.at.take()), ("SUBSCRIBE", to.clone())] {
            let Some(id) = id else { continue };
            for e in ABOUT {
                out.push(self.say(cmd, Some(e), json!({ "channel_id": id })));
            }
        }
        if to.is_some() {
            out.push(self.who());
        }
        self.at = to;
    }
    /// One message from Discord. What there is to answer goes to `out`.
    pub fn hear(&mut self, m: &Value, out: &mut Vec<Value>) -> Told {
        let (cmd, evt, data) = (m["cmd"].as_str().unwrap_or_default(), m["evt"].as_str().unwrap_or_default(), &m["data"]);
        let was = self.call.clone();
        match (cmd, evt) {
            ("AUTHENTICATE", "ERROR") => return Told::Out,
            ("AUTHENTICATE", _) => {
                self.me = number(&data["user"]["id"]).unwrap_or_default();
                // If we may not, it says so, and nothing comes of it.
                out.push(self.say("SUBSCRIBE", Some("SCREENSHARE_STATE_UPDATE"), json!({})));
                out.push(self.say("SUBSCRIBE", Some("VOICE_CHANNEL_SELECT"), json!({})));
                out.push(self.who());
                return Told::In;
            }
            ("GET_SELECTED_VOICE_CHANNEL", "ERROR") => {}
            ("GET_SELECTED_VOICE_CHANNEL", _) => {
                let id = number(&data["id"]);
                if id.is_none() || id != self.at {
                    self.call = None;
                    self.go_to(id, out);
                } else {
                    let talks = |id: &str| was.as_ref().is_some_and(|c| c.people.iter().any(|p| p.id == id && p.talks));
                    let all = data["voice_states"].as_array().into_iter().flatten().filter_map(Person::read);
                    let people = all.map(|p| Person { talks: talks(&p.id) && !p.muted, ..p }).collect();
                    self.call = Some(Call { name: data["name"].as_str().unwrap_or_default().chars().take(100).collect(), people, me: self.me.clone(), streams: self.streams });
                }
            }
            ("DISPATCH", "SCREENSHARE_STATE_UPDATE") => {
                self.streams = data["active"] == true;
                if let Some(c) = &mut self.call {
                    c.streams = self.streams;
                }
            }
            (_, "VOICE_CHANNEL_SELECT") if cmd == "DISPATCH" => {
                let to = number(&data["channel_id"]);
                if to != self.at {
                    self.call = None;
                    self.go_to(to, out);
                }
            }
            ("DISPATCH", "VOICE_STATE_CREATE" | "VOICE_STATE_UPDATE") => {
                if let (Some(c), Some(mut p)) = (&mut self.call, Person::read(data)) {
                    match c.people.iter_mut().find(|x| x.id == p.id) {
                        Some(x) => {
                            p.talks = x.talks && !p.muted;
                            *x = p;
                        }
                        None => c.people.push(p),
                    }
                }
            }
            ("DISPATCH", "VOICE_STATE_DELETE") => {
                if let (Some(c), Some(id)) = (&mut self.call, number(&data["user"]["id"])) {
                    c.people.retain(|p| p.id != id);
                }
            }
            ("DISPATCH", "SPEAKING_START" | "SPEAKING_STOP") => {
                let id = number(&data["user_id"]);
                if let Some(p) = self.call.iter_mut().flat_map(|c| &mut c.people).find(|p| Some(&p.id) == id.as_ref()) {
                    p.talks = evt == "SPEAKING_START";
                }
            }
            _ => {}
        }
        if self.call == was {
            Told::Nothing
        } else {
            Told::Changed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn someone(id: &str, name: &str, s: Value) -> Value {
        json!({ "nick": name, "user": { "id": id, "username": "u", "avatar": "a_12ef" }, "voice_state": s, "volume": 100 })
    }
    fn event(e: &str, data: Value) -> Value {
        json!({ "cmd": "DISPATCH", "evt": e, "data": data })
    }
    fn in_a_call() -> Talk {
        let (mut t, mut out) = (Talk::default(), vec![]);
        assert_eq!(t.hear(&json!({ "cmd": "AUTHENTICATE", "data": { "user": { "id": "2" } } }), &mut out), Told::In);
        assert_eq!(out.iter().map(|m| m["cmd"].as_str().unwrap()).collect::<Vec<_>>(), ["SUBSCRIBE", "SUBSCRIBE", "GET_SELECTED_VOICE_CHANNEL"]);
        let all = json!({ "cmd": "GET_SELECTED_VOICE_CHANNEL", "data": { "id": "77", "name": "Lounge", "voice_states": [someone("1", "Mia", json!({})), someone("2", "Ben", json!({ "self_mute": true }))] } });
        out.clear();
        // First it listens, and then it asks again who is there.
        assert_eq!(t.hear(&all, &mut out), Told::Nothing);
        assert!(out.len() == 6 && out[0]["args"]["channel_id"] == "77" && out[5]["cmd"] == "GET_SELECTED_VOICE_CHANNEL");
        out.clear();
        assert_eq!((t.hear(&all, &mut out), out.len()), (Told::Changed, 0));
        t
    }
    fn seen(t: &Talk) -> Vec<(&str, bool, bool, bool)> {
        t.call.iter().flat_map(|c| &c.people).map(|p| (p.name.as_str(), p.talks, p.muted, p.deaf)).collect()
    }
    #[test]
    fn people_come_talk_and_leave() {
        let (mut t, mut out) = (in_a_call(), vec![]);
        assert_eq!(seen(&t), [("Mia", false, false, false), ("Ben", false, true, false)]);
        assert_eq!(t.hear(&event("SPEAKING_START", json!({ "user_id": "1" })), &mut out), Told::Changed);
        assert_eq!(t.hear(&event("SPEAKING_START", json!({ "user_id": "9" })), &mut out), Told::Nothing);
        t.hear(&event("VOICE_STATE_CREATE", someone("3", "Ada", json!({ "self_deaf": true }))), &mut out);
        assert_eq!(seen(&t), [("Mia", true, false, false), ("Ben", false, true, false), ("Ada", false, true, true)]);
        // Whoever mutes themselves in the middle of a word is silent.
        t.hear(&event("VOICE_STATE_UPDATE", someone("1", "Mia", json!({ "self_mute": true }))), &mut out);
        t.hear(&event("VOICE_STATE_DELETE", someone("2", "Ben", json!({}))), &mut out);
        assert_eq!(seen(&t), [("Mia", false, true, false), ("Ada", false, true, true)]);
        assert!(out.is_empty());
    }
    #[test]
    fn the_user_is_one_of_them_and_has_wishes() {
        let (mut t, mut out) = (in_a_call(), vec![]);
        let stands = |t: &Talk| t.call.as_ref().unwrap().stands();
        assert_eq!(stands(&t), (true, false));
        assert_eq!(Wish::Mute.order(stands(&t)).1, json!({ "mute": false }));
        t.hear(&event("VOICE_STATE_UPDATE", someone("2", "Ben", json!({ "self_deaf": true }))), &mut out);
        assert_eq!(Wish::Mute.order(stands(&t)).1, json!({ "mute": false, "deaf": false }));
        assert_eq!(Wish::Deafen.order(stands(&t)).1, json!({ "deaf": false }));
        assert_eq!(Wish::Leave.order((false, false)).1.to_string(), r#"{"channel_id":null}"#);
        assert_eq!(t.hear(&event("SCREENSHARE_STATE_UPDATE", json!({ "active": true })), &mut out), Told::Changed);
        assert!(t.call.as_ref().unwrap().streams);
        assert!(Wish::ALL.iter().all(|w| Wish::read(w.1) == Some(w.0) && w.0.word() == w.1) && Wish::read("x").is_none());
    }
    #[test]
    fn another_channel_and_none() {
        let (mut t, mut out) = (in_a_call(), vec![]);
        assert_eq!(t.hear(&event("VOICE_CHANNEL_SELECT", json!({ "channel_id": "88", "guild_id": null })), &mut out), Told::Changed);
        assert!(t.call.is_none() && out.len() == 11 && out[0]["cmd"] == "UNSUBSCRIBE" && out[5]["args"]["channel_id"] == "88");
        out.clear();
        // An answer about the one before comes late.
        t.hear(&json!({ "cmd": "GET_SELECTED_VOICE_CHANNEL", "data": { "id": "88", "name": "", "voice_states": [] } }), &mut out);
        assert!(t.call.is_some() && out.is_empty());
        t.hear(&event("VOICE_CHANNEL_SELECT", json!({ "channel_id": null })), &mut out);
        assert!(t.call.is_none() && out.len() == 5);
        assert_eq!(t.hear(&json!({ "cmd": "GET_SELECTED_VOICE_CHANNEL", "data": null }), &mut vec![]), Told::Nothing);
    }
    #[test]
    fn what_is_not_as_it_should_be_does_no_harm() {
        assert_eq!([&b""[..], b"f", b"fo", b"foo", b"\xfb\xff\xfe?"].map(letters), ["", "Zg", "Zm8", "Zm9v", "-__-Pw"]);
        let p = Person::read(&json!({ "user": { "id": "5", "username": "kim", "avatar": "../../x" } })).unwrap();
        assert!(p.name == "kim" && p.picture().is_none() && !p.muted);
        assert_eq!(Person::read(&json!({ "user": { "id": "../5" } })), None);
        assert_eq!(Talk::default().hear(&json!({ "cmd": "AUTHENTICATE", "evt": "ERROR", "data": { "code": 4009 } }), &mut vec![]), Told::Out);
        assert_eq!(Talk::default().hear(&json!([1]), &mut vec![]), Told::Nothing);
        assert!(app(" 123456789012345678\n").is_some() && app("my app").is_none() && app("12").is_none());
    }
}
