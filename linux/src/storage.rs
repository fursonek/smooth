//! Separate XDG roots. A private, unique sibling temporary file followed by
//! fsync, rename and a directory sync also works across interrupted upgrades.
use crate::{
    state::{State, Timer},
    util::*,
};
use serde::Serialize;
use smooth_core::{
    config::Config,
    stash::{Picture, StashKind},
    store::{self, KeptTimer},
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
pub fn atomic(path: &Path, b: &[u8]) -> io::Result<()> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let tmp = dir.join(format!(".smooth.{}.{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    let mut f = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    let result = (|| {
        f.write_all(b)?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        File::open(dir)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
pub fn save<T: Serialize>(name: &str, v: &T) -> io::Result<()> {
    atomic(&data_dir().join(name), &serde_json::to_vec(v)?)
}
pub fn config_file() -> PathBuf {
    config_dir().join("config.toml")
}
pub fn config(path: &Path) -> io::Result<Config> {
    let bytes = match fs::read(path) {
        Ok(v) => v,
        Err(e) if e.kind() == io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(e),
    };
    let text = std::str::from_utf8(&bytes).unwrap_or_default().trim_start_matches('\u{feff}');
    let mut c = Config::parse(text);
    // The previous Linux Larger preset was 125%, unlike Windows.
    if text.parse::<toml::Table>().ok().and_then(|t| t.get("general")?.get("size")?.as_str().map(str::to_owned)).as_deref() == Some("larger") {
        c.general.size = 125.;
    }
    // On Linux the primary three islands are optional too. Respect an
    // explicit, valid order even when an unrelated key needs repair.
    if let Some(v) = text.parse::<toml::Table>().ok().and_then(|t| t.get("bar")?.get("order").cloned()) {
        if let Ok(order) = v.try_into::<Vec<smooth_core::config::Island>>() {
            c.bar.order = order;
            repair(&mut c);
        }
    }
    if text.parse::<toml::Table>().is_err() || std::str::from_utf8(&bytes).is_err() {
        atomic(&path.with_extension("broken.toml"), &bytes)?;
    }
    if toml::from_str::<Config>(text).ok().as_ref() != Some(&c) || bytes.is_empty() {
        save_config(path, &c)?;
    }
    Ok(c)
}
pub fn repair(c: &mut Config) {
    let wanted = c.bar.order.clone();
    c.repair();
    c.bar.order.retain(|i| wanted.contains(i));
}
pub fn save_config(path: &Path, c: &Config) -> io::Result<()> {
    atomic(path, toml::to_string_pretty(c).map_err(io::Error::other)?.as_bytes())
}
// Keep the key separate from XDG data and portable settings. A missing
// key must never replace an existing encrypted history with an empty one.
const MAGIC: &[u8] = b"SmoothXC1";
fn vault(create: bool) -> io::Result<chacha20poly1305::XChaCha20Poly1305> {
    use chacha20poly1305::{aead::OsRng, KeyInit, XChaCha20Poly1305 as Cipher};
    let path = config_dir().join("clipboard.key");
    fs::DirBuilder::new().recursive(true).mode(0o700).create(config_dir())?;
    if create && !path.try_exists()? {
        let bytes = Cipher::generate_key(&mut OsRng);
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        File::open(config_dir())?.sync_all()?;
    }
    Cipher::new_from_slice(&fs::read(path)?).map_err(|_| io::Error::other("Invalid clipboard key"))
}
fn protect(st: &State) -> io::Result<()> {
    use chacha20poly1305::aead::{Aead, AeadCore, OsRng};
    let cipher = vault(true)?;
    let nonce = chacha20poly1305::XChaCha20Poly1305::generate_nonce(&mut OsRng);
    let plain = serde_json::to_vec(&st.stash)?;
    let sealed = cipher.encrypt(&nonce, plain.as_slice()).map_err(|_| io::Error::other("Cannot encrypt clipboard history"))?;
    atomic(&data_dir().join("stash.json"), &[MAGIC, &nonce, &sealed].concat())
}
fn restore(data: &[u8]) -> io::Result<smooth_core::stash::Stash> {
    use chacha20poly1305::{aead::Aead, XNonce};
    let Some(data) = data.strip_prefix(MAGIC) else { return Ok(serde_json::from_slice(data)?) };
    let (nonce, sealed) = data.split_at_checked(24).ok_or(io::ErrorKind::InvalidData)?;
    let plain = vault(false)?.decrypt(XNonce::from_slice(nonce), sealed).map_err(|_| io::Error::other("Cannot open clipboard history"))?;
    Ok(serde_json::from_slice(&plain)?)
}
pub fn tidy(st: &mut State) -> io::Result<()> {
    st.stash.most = Some(st.cfg.feeds.remember);
    if let Some(gone) = st.stash.tidy(now(), st.cfg.feeds.forget_days) {
        stash(st, gone)?
    }
    Ok(())
}
pub fn load(st: &mut State) -> io::Result<()> {
    let d = data_dir();
    st.habits = store::load(&d.join("habits.json"));
    st.todos = store::load(&d.join("todos.json"));
    st.own = store::load(&d.join("events.json"));
    let path = d.join("stash.json");
    if path.try_exists()? {
        let data = fs::read(&path)?;
        match restore(&data) {
            Ok(history) => {
                st.stash = history;
                if st.stash.forget_codes() || !data.starts_with(MAGIC) {
                    protect(st)?
                }
            }
            Err(_) => {
                // Preserve a damaged or inaccessible file byte for byte.
                let backup = path.with_file_name(format!("stash-unreadable-{}-{}", now(), std::process::id()));
                fs::hard_link(&path, backup)?;
                fs::remove_file(path)?;
                eprintln!("Smooth: unreadable clipboard history preserved in data directory");
            }
        }
    }
    tidy(st)?;
    st.screen = store::load(&d.join("screen.json"));
    let saved: KeptTimer = store::load(&d.join("timer.json"));
    if let Some(ms) = saved.now(now()) {
        let left = Duration::from_millis(ms as u64);
        if saved.total == 0 {
            let mut t = Timer::up(left);
            t.paused = saved.paused.then_some(left);
            st.timer = Some(t)
        } else if let Some(ends) = Instant::now().checked_add(left) {
            st.timer = Some(Timer { total: saved.total, ends, paused: saved.paused.then_some(left), focus: saved.focus });
        }
    }
    Ok(())
}
pub fn timer(st: &State) -> io::Result<()> {
    let t = st.timer.as_ref().map(|t| KeptTimer { total: t.total, at: now(), left: t.left().as_millis() as i64, paused: t.paused.is_some(), focus: t.focus }).unwrap_or_default();
    save("timer.json", &t)
}
pub fn stash(st: &mut State, gone: Vec<String>) -> io::Result<()> {
    protect(st)?;
    let root = data_dir().join("stash");
    for name in gone {
        let path = Path::new(&name);
        if path.parent() == Some(&root) && path.file_name().is_some_and(|s| s.to_string_lossy().starts_with("Smooth-")) {
            let _ = fs::remove_file(path);
            st.icons.borrow_mut().retain(|key, _| !key.ends_with(&name));
        }
    }
    st.clips = st.stash.find(st.draft(crate::state::Field::Clips), st.sort);
    st.selected = st.selected.min(st.clips.len().saturating_sub(1));
    Ok(())
}
pub fn picture(st: &mut State, bytes: Vec<u8>, shot: bool, replace: Option<u64>) -> io::Result<(u64, String)> {
    use std::hash::{DefaultHasher, Hasher};
    let reader = png::Decoder::new(std::io::Cursor::new(&bytes)).read_info().map_err(io::Error::other)?;
    let (w, h) = reader.info().size();
    if w as u64 * h as u64 > 100_000_000 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut hash = DefaultHasher::new();
    hash.write(&bytes);
    let p = data_dir().join("stash").join(format!("Smooth-{:016x}.png", hash.finish()));
    if !p.is_file() || fs::read(&p)? != bytes {
        atomic(&p, &bytes)?
    }
    let pic = Picture { w, h, bytes: bytes.len() as u64, shot };
    let path = p.to_string_lossy().into_owned();
    let kind = StashKind::Image(path.clone());
    if let Some(item) = st.stash.items.iter_mut().find(|i| Some(i.id) == replace && i.shot()) {
        let id = item.id;
        let old = std::mem::replace(&mut item.kind, kind);
        item.picture = Some(pic);
        let gone = match old {
            StashKind::Image(s) if s != path => vec![s],
            _ => vec![],
        };
        stash(st, gone)?;
        return Ok((id, path));
    }
    let gone = st.stash.push(kind, now(), Some(pic));
    stash(st, gone)?;
    Ok((st.stash.items[0].id, path))
}
pub fn private(types: &[String]) -> bool {
    types.iter().any(|t| {
        let lower = t.to_ascii_lowercase();
        ["passwordmanagerhint", "secret", "x-kde-password", "x-keepass", "sensitive", "excludeclipboardcontentfrommonitorprocessing", "concealed"].iter().any(|x| lower.contains(x))
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn individual_repair_and_recovery() {
        let d = std::env::temp_dir().join(format!("smooth-storage-{}", std::process::id()));
        let p = d.join("config.toml");
        atomic(&p, b"[bar]\nicon_size=80\nedge='top'\nhide=false").unwrap();
        let c = config(&p).unwrap();
        assert_eq!(c.bar.edge, smooth_core::config::Edge::Top);
        assert_eq!(c.bar.icon_size, 32.);
        assert_eq!(config(&p).unwrap(), c);
        atomic(&p, b"bad [").unwrap();
        config(&p).unwrap();
        assert_eq!(fs::read(p.with_extension("broken.toml")).unwrap(), b"bad [");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn excludes_secrets() {
        for s in ["x-kde-passwordManagerHint", "application/x-secret", "application/x-keepass2"] {
            assert!(private(&["text/plain".into(), s.into()]))
        }
        assert!(!private(&["text/uri-list".into()]));
    }
}
