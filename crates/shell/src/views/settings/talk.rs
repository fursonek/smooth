//! Discord: the call on the bar.
use super::windows::Thing;
use super::*;
use crate::call::Do;
use crate::views::call::stands;
use smooth_platform::discord::Stand;

pub fn page(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg.discord;
    l.section("Your call");
    l.toggle("Show who is in the call", "On the bar, with who talks and who is muted or deafened", cfg.call, |c| c.discord.call ^= true);
    if !cfg.call {
        return;
    }
    l.toggle("Pictures of people", "They come from Discord. Off: their first letters", cfg.faces, |c| c.discord.faces ^= true);
    l.toggle("Small picture of streams and cameras", "While Discord is behind other windows or minimised", cfg.picture, |c| c.discord.picture ^= true);
    if cfg.picture {
        l.note("It has the place and the size that videos have under “Islands”. Discord has to stay open: when you minimise it, Uni Launcher keeps it just outside of the screen so that the picture goes on. Closed to the tray, it shows nothing.");
    }
    l.toggle("Show the small picture in your stream", "Off: while you share your screen, only you can see it", cfg.in_stream, |c| c.discord.in_stream ^= true);
    l.section("Connection");
    if cfg.app.is_empty() {
        l.field("Application ID", "Discord gives you one for free. Paste it and press Enter", Field::Discord, "1234567890…");
        l.button("The page where you make one", "", tr("Open"), Act::Url("https://discord.com/developers/applications".into()));
        return l.note("On that page: choose “New Application” and name it Uni Launcher. Under “OAuth2” switch on “Public Client”, add http://127.0.0.1 as a redirect and save. Then copy the “Client ID”. Uni Launcher never needs the client secret, so give that to nobody.");
    }
    let s = &st.talks.stand;
    let (title, sub) = stands(s);
    let connect = match s {
        Stand::Ask => Some("Connect"),
        Stand::Wrong(_) => Some(tr("Try again")),
        _ => None,
    };
    if *s == Stand::In && !st.talks.can.0 {
        l.button("Buttons to mute, deafen and leave", "Discord has to ask you once more, as Uni Launcher may only look so far", "Allow", Act::Talk(Do::Anew));
    }
    let mut b: Vec<(&str, Kind, Act)> = vec![("Disconnect", Kind::Normal, Act::Talk(Do::Forget))];
    b.extend(connect.map(|c| (c, Kind::Primary, Act::Talk(Do::Connect))));
    l.thing(Thing { lit: *s == Stand::In, warn: matches!(s, Stand::Wrong(_)), ..Thing::new(g::HEADPHONES, title, &sub) }, &b);
    l.note("It works with the Discord app on this computer, also while its window is closed or minimised, but not with Discord in a browser. To take the permission back at Discord too, look there under “Authorized Apps”.");
}
