//! Channels of Discord to jump to. Only links are kept: no account, no token, and nothing is asked of Discord.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    pub name: String,
    #[serde(default)]
    pub server: String,
    pub link: String,
}

/// The server and the channel a link leads to. Everything else in it is dropped, so what is opened later is made
/// of two numbers and never of the text somebody pasted.
fn ids(link: &str) -> Option<(&str, &str)> {
    let rest = link.trim().strip_prefix("https://")?;
    let (host, path) = rest.split_once('/')?;
    if !matches!(host, "discord.com" | "ptb.discord.com" | "canary.discord.com" | "discordapp.com") {
        return None;
    }
    let mut parts = path.split(['?', '#']).next()?.strip_prefix("channels/")?.split('/');
    let (server, channel) = (parts.next()?, parts.next()?);
    let number = |s: &str| (1..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    ((server == "@me" || number(server)) && number(channel)).then_some((server, channel))
}

/// A pasted link in the form in which it is kept, or nothing if it does not lead to a channel.
pub fn link(text: &str) -> Option<String> {
    ids(text).map(|(s, c)| format!("https://discord.com/channels/{s}/{c}"))
}

/// A link that invites people to a server. It is easily taken for the link of a channel.
pub fn invitation(text: &str) -> bool {
    let t = text.trim();
    let t = t.strip_prefix("https://").unwrap_or(t);
    ["discord.gg/", "discord.com/invite/", "discordapp.com/invite/"].iter().any(|p| t.starts_with(p))
}

impl Channel {
    /// `typed` is “name, server”. Without a server it is the one of another channel from the same place.
    pub fn new(link: &str, typed: &str, known: &[Channel]) -> Option<Channel> {
        let link = self::link(link)?;
        let (name, server) = typed.split_once(',').unwrap_or((typed, ""));
        let name = name.trim().trim_start_matches('#').trim();
        if name.is_empty() {
            return None;
        }
        let place = |l: &str| ids(l).map(|i| i.0.to_string());
        let server = match server.trim() {
            "" => known.iter().find(|k| !k.server.is_empty() && place(&k.link) == place(&link)).map_or(String::new(), |k| k.server.clone()),
            s => s.to_string(),
        };
        Some(Channel { name: name.into(), server, link })
    }
    /// A conversation outside of any server.
    pub fn direct(&self) -> bool {
        ids(&self.link).is_some_and(|i| i.0 == "@me")
    }
    /// What opens it: in the program if there is one, else in the browser.
    pub fn target(&self, program: bool) -> Option<String> {
        ids(&self.link).map(|(s, c)| if program { format!("discord://-/channels/{s}/{c}") } else { format!("https://discord.com/channels/{s}/{c}") })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_links_to_channels_count() {
        assert_eq!(link(" https://discord.com/channels/12/34 ").as_deref(), Some("https://discord.com/channels/12/34"));
        assert_eq!(link("https://ptb.discord.com/channels/@me/34/56?x=1").as_deref(), Some("https://discord.com/channels/@me/34"));
        for bad in [
            "",
            "https://discord.com/channels/12",
            "https://discord.com/channels/12/",
            "http://discord.com/channels/12/34",
            "https://discord.com.evil.example/channels/12/34",
            "https://evil.example/https://discord.com/channels/12/34",
            "https://discord.com/channels/12/34\" --flag",
            "https://discord.com/channels/12/..",
            "https://discord.com/channels/12/123456789012345678901",
            "https://discord.gg/abc",
            "C:\\Windows\\System32\\calc.exe",
        ] {
            assert_eq!(link(bad), None, "{bad}");
        }
    }
    #[test]
    fn invitations_are_told_apart() {
        for yes in ["https://discord.gg/abc", " discord.gg/abc", "https://discord.com/invite/abc"] {
            assert!(invitation(yes) && link(yes).is_none(), "{yes}");
        }
        assert!(!invitation("https://discord.com/channels/12/34") && !invitation("discord"));
    }
    #[test]
    fn a_channel_takes_its_server_from_its_neighbours() {
        let a = Channel::new("https://discord.com/channels/12/34", "# general , Dota Squad", &[]).unwrap();
        assert_eq!((a.name.as_str(), a.server.as_str(), a.direct()), ("general", "Dota Squad", false));
        let known = [a];
        assert_eq!(Channel::new("https://discord.com/channels/12/35", "clips", &known).unwrap().server, "Dota Squad");
        assert_eq!(Channel::new("https://discord.com/channels/13/35", "clips", &known).unwrap().server, "");
        assert_eq!(Channel::new("https://discord.com/channels/12/35", " , x", &known), None);
        assert!(Channel::new("https://discord.com/channels/@me/35", "Ola", &known).unwrap().direct());
    }
    /// The file can be changed by hand, so a link is looked at again before it is opened.
    #[test]
    fn nothing_else_is_ever_opened() {
        let c = |l: &str| Channel { name: "x".into(), server: String::new(), link: l.into() };
        assert_eq!(c("https://discord.com/channels/12/34").target(true).as_deref(), Some("discord://-/channels/12/34"));
        assert_eq!(c("https://discord.com/channels/12/34").target(false).as_deref(), Some("https://discord.com/channels/12/34"));
        assert_eq!(c("calc.exe").target(true), None);
    }
}
