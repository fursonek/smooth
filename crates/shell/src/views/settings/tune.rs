//! Spotify: the sign-in.
use super::windows::Thing;
use super::*;
use crate::tune::Do;
use crate::views::tune::stands;
use smooth_core::spotify::BACK;
use smooth_platform::spotify::Stand;

pub fn page(l: &mut List) {
    let st = l.ui.st;
    l.section("Connection");
    if st.cfg.spotify.app.is_empty() {
        l.field("Client ID", "Spotify gives you one for free. Paste it and press Enter", Field::Spotify, "0123456789abcdef…");
        l.button("The page where you make one", "Sign in there with your own account", tr("Open"), Act::Url("https://developer.spotify.com/dashboard".into()));
        l.button("The address it asks for", BACK, tr("Copy"), Act::Copy(BACK.into()));
        return l.note("On that page: choose “Create app” and name it Uni Launcher, with any description. Paste the address above under “Redirect URIs” and choose “Add”. Tick “Web API” and “Web Playback SDK”, then save. Copy the “Client ID”. Uni Launcher never needs the client secret, so give that to nobody.");
    }
    let s = &st.tunes.stand;
    let (title, sub) = stands(s);
    let mut b: Vec<(&str, Kind, Act)> = vec![("Disconnect", Kind::Normal, Act::Tune(Do::Forget))];
    match s {
        Stand::Ask => b.push(("Connect", Kind::Primary, Act::Tune(Do::SignIn))),
        Stand::Wrong(_) => b.push((tr("Try again"), Kind::Primary, Act::Tune(Do::SignIn))),
        Stand::In => b.push((tr("Open"), Kind::Primary, Act::Open(What::Spotify))),
        Stand::Asks => b.push(("Open it again", Kind::Normal, Act::Tune(Do::SignIn))),
    }
    l.thing(Thing { lit: *s == Stand::In, warn: matches!(s, Stand::Wrong(_)), ..Thing::new(g::MUSIC, title, &sub) }, &b);
    l.note("You need Spotify Premium, but not the Spotify app. The music comes from Spotify’s own player, in the browser that is part of Windows. It starts with the first song and ends ten minutes after the last one. Open Spotify in Uni Launcher from the home panel, or type “Spotify” into the search.");
    l.note("About every half year Spotify wants you to sign in again. To take the permission back at Spotify too, look on spotify.com under “Manage apps”.");
}
