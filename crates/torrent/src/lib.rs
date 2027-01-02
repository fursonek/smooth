//! Fetches torrents. This runs in a process of its own that can start no other: what it reads comes from strangers. It is told what to do
//! over its input and answers over its output, and ends when nobody listens any more. Everything that comes is held against the checksums
//! of the torrent, and where the files go is decided by whoever asks.
use anyhow::{bail, Context, Result};
use librqbit::api::TorrentIdOrHash;
use librqbit::storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage};
use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, ConnectionOptions, DhtSessionConfig, ManagedTorrentShared, Session, SessionOptions, TorrentMetadata, TorrentStatsState};
use smooth_core::torrent::{hex, unhex, Order, Told};
use std::fs::File;
use std::io::{BufRead, Write};
use std::net::SocketAddr;
use std::os::windows::fs::FileExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Until this process is no longer needed.
pub fn serve() -> i32 {
    if !smooth_platform::torrent::confine() {
        // It works, but not as it should.
        say(&Told::Failed("Windows did not allow to lock it in".into()));
        return 1;
    }
    let (to, mut orders) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for l in std::io::stdin().lock().lines().map_while(std::result::Result::ok) {
            if to.send(Order::read(&l)).is_err() {
                break;
            }
        }
    });
    let Ok(rt) = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() else { return 1 };
    rt.block_on(async {
        let mut work = None::<tokio::task::JoinHandle<()>>;
        // `None` as soon as nobody is at the other end.
        while let Some(o) = orders.recv().await {
            if let Some(w) = work.take() {
                w.abort();
                let _ = w.await;
            }
            work = Some(tokio::spawn(async move {
                let r = match o {
                    Some(Order::Find(link)) => find(&link, &[]).await.map(|b| say(&Told::Found(hex(&b)))),
                    Some(Order::Fetch { torrent, files, sizes, share, peers }) => fetch(torrent, files, sizes, share, peers, &say).await.map(|_| say(&Told::Done)),
                    None => Err(anyhow::anyhow!("This is not understood")),
                };
                if let Err(e) = r {
                    say(&Told::Failed(plain(&e)));
                }
            }));
        }
    });
    // The rest need not be tidied up.
    rt.shutdown_timeout(Duration::from_secs(1));
    0
}
fn say(t: &Told) {
    let mut o = std::io::stdout().lock();
    if writeln!(o, "{}", t.line()).and_then(|_| o.flush()).is_err() {
        std::process::exit(0);
    }
}
fn plain(e: &anyhow::Error) -> String {
    let full = e.chain().filter_map(|e| e.downcast_ref::<std::io::Error>()).any(|e| matches!(e.raw_os_error(), Some(112 | 39)));
    if full {
        "There is not enough room on the disk".into()
    } else {
        e.to_string()
    }
}

/// Nobody can connect from outside, and no router is asked to let them.
async fn session(share: bool) -> Result<Arc<Session>> {
    let o = SessionOptions {
        dht: Some(DhtSessionConfig { bootstrap_addrs: None, port: None, persistence: None }),
        fastresume: false,
        persistence: None,
        listen: None,
        connect: Some(ConnectionOptions::default()),
        disable_upload: !share,
        disable_local_service_discovery: true,
        ..Default::default()
    };
    // The folder is never used: each file has its own place.
    Session::new_with_opts(std::env::temp_dir(), o).await.context("The network does not work")
}

async fn find(link: &str, peers: &[SocketAddr]) -> Result<Vec<u8>> {
    let s = session(false).await?;
    let o = AddTorrentOptions { list_only: true, initial_peers: Some(peers.to_vec()).filter(|p| !p.is_empty()), ..Default::default() };
    let AddTorrentResponse::ListOnly(l) = s.add_torrent(AddTorrent::from_url(link), Some(o)).await? else { bail!("This is not understood") };
    Ok(l.torrent_bytes.to_vec())
}

async fn fetch(torrent: String, files: Vec<Option<String>>, sizes: Vec<u64>, share: bool, peers: Vec<SocketAddr>, say: &(dyn Fn(&Told) + Send + Sync)) -> Result<()> {
    let bytes = unhex(&torrent).context("This is not a torrent")?;
    let s = session(share).await?;
    let places = Places { files: files.into(), sizes: sizes.into() };
    let o = AddTorrentOptions {
        overwrite: true,
        output_folder: Some(std::env::temp_dir().to_string_lossy().into_owned()),
        initial_peers: Some(peers).filter(|p| !p.is_empty()),
        storage_factory: Some(places.boxed()),
        ..Default::default()
    };
    let t = s.add_torrent(AddTorrent::from_bytes(bytes), Some(o)).await?.into_handle().context("This is not understood")?;
    loop {
        let now = t.stats();
        if let Some(e) = now.error {
            bail!("{}", e.lines().next().unwrap_or("The download has stopped by itself").trim());
        }
        if now.finished && !matches!(now.state, TorrentStatsState::Initializing { .. }) {
            break;
        }
        let others = now.live.as_ref().map_or(0, |l| l.snapshot.peer_stats.live);
        say(&Told::At { have: now.progress_bytes, others, checks: matches!(now.state, TorrentStatsState::Initializing { .. }) });
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    // It lets go of the files, and everybody is left.
    s.delete(TorrentIdOrHash::Id(t.id()), false).await?;
    drop(t);
    s.stop().await;
    Ok(())
}

/// Where each file goes, as it was told. The names in the torrent are not looked at.
#[derive(Clone)]
struct Places {
    files: Arc<[Option<String>]>,
    sizes: Arc<[u64]>,
}
impl StorageFactory for Places {
    type Storage = Store;
    fn create(&self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> Result<Store> {
        Ok(Store { places: self.clone(), open: Arc::new([]) })
    }
    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}
struct Store {
    places: Places,
    open: Arc<[Option<File>]>,
}
impl Store {
    fn file(&self, i: usize) -> Result<&File> {
        self.open.get(i).and_then(|f| f.as_ref()).context("There is no such file")
    }
    fn end(&self, i: usize, at: u64, n: usize) -> Result<()> {
        // Never beyond what was asked for.
        let end = at.checked_add(n as u64).context("There is no such place")?;
        if self.places.sizes.get(i).is_none_or(|s| end > *s) {
            bail!("There is no such place");
        }
        Ok(())
    }
}
impl TorrentStorage for Store {
    fn init(&mut self, _: &ManagedTorrentShared, m: &TorrentMetadata) -> Result<()> {
        let same = m.file_infos.len() == self.places.files.len() && m.file_infos.iter().zip(self.places.sizes.iter()).all(|(f, s)| f.len == *s);
        if !same {
            bail!("This is not the torrent it was");
        }
        let mut all = vec![];
        for (f, size) in self.places.files.iter().zip(self.places.sizes.iter()) {
            let Some(p) = f else {
                all.push(None);
                continue;
            };
            if let Some(dir) = Path::new(p).parent() {
                std::fs::create_dir_all(dir)?;
            }
            let file = File::options().create(true).truncate(false).read(true).write(true).open(p)?;
            smooth_platform::fetch::sparse(&file);
            // Longer than it should be it cannot become.
            if file.metadata()?.len() > *size {
                file.set_len(*size)?;
            }
            all.push(Some(file));
        }
        self.open = all.into();
        Ok(())
    }
    fn pread_exact(&self, i: usize, mut at: u64, mut b: &mut [u8]) -> Result<()> {
        if matches!(self.places.files.get(i), Some(None)) {
            b.fill(0);
            return Ok(());
        }
        let f = self.file(i)?;
        while !b.is_empty() {
            let n = f.seek_read(b, at)?;
            if n == 0 {
                bail!("It ends here");
            }
            (b, at) = (&mut b[n..], at + n as u64);
        }
        Ok(())
    }
    fn pwrite_all(&self, i: usize, mut at: u64, mut b: &[u8]) -> Result<()> {
        self.end(i, at, b.len())?;
        if matches!(self.places.files.get(i), Some(None)) {
            return Ok(());
        }
        let f = self.file(i)?;
        while !b.is_empty() {
            let n = f.seek_write(b, at)?;
            (b, at) = (&b[n..], at + n as u64);
        }
        Ok(())
    }
    // What is to go is decided elsewhere.
    fn remove_file(&self, _: usize, _: &Path) -> Result<()> {
        Ok(())
    }
    fn remove_directory_if_empty(&self, _: &Path) -> Result<()> {
        Ok(())
    }
    fn ensure_file_length(&self, i: usize, n: u64) -> Result<()> {
        self.end(i, 0, n as usize)?;
        Ok(self.file(i)?.set_len(n)?)
    }
    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(Store { places: self.places.clone(), open: self.open.clone() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use librqbit::{create_torrent, CreateTorrentOptions, ListenerOptions};
    use std::sync::Mutex;

    fn data(n: usize, mut x: u32) -> Vec<u8> {
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 24) as u8
            })
            .collect()
    }
    /// Somebody on this computer who has it, and nobody else knows.
    async fn other(dir: &Path) -> (Arc<Session>, SocketAddr, Vec<u8>) {
        let o = SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions { listen_addr: "127.0.0.1:0".parse().unwrap(), ..Default::default() }),
            ..Default::default()
        };
        let s = Session::new_with_opts(dir.into(), o).await.unwrap();
        let made = create_torrent(dir, CreateTorrentOptions::default(), &librqbit::spawn_utils::BlockingSpawner::new(1)).await.unwrap();
        let bytes = made.as_bytes().unwrap();
        let o = AddTorrentOptions { overwrite: true, output_folder: Some(dir.to_string_lossy().into_owned()), ..Default::default() };
        let t = s.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(o)).await.unwrap().into_handle().unwrap();
        t.wait_until_completed().await.unwrap();
        let at = SocketAddr::new("127.0.0.1".parse().unwrap(), s.listen_addr().unwrap().port());
        (s, at, bytes.to_vec())
    }
    #[test]
    fn comes_whole_and_mends_what_is_wrong() {
        let root = std::env::temp_dir().join(format!("smooth-torrent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (from, to) = (root.join("from"), root.join("to"));
        std::fs::create_dir_all(from.join("sub")).unwrap();
        let (a, b) = (data(3 << 20, 1), data(700_001, 2));
        std::fs::write(from.join("a.bin"), &a).unwrap();
        std::fs::write(from.join("sub").join("b.bin"), &b).unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let (_s, at, bytes) = other(&from).await;
            let t = smooth_core::torrent::read(&bytes).unwrap();
            assert_eq!((t.size, t.files.len()), (a.len() as u64 + b.len() as u64, 2));
            // Behind a link there is the same.
            let same = librqbit::torrent_from_bytes(bytes.as_slice()).unwrap().info_hash;
            let link = format!("magnet:?xt=urn:btih:{same:?}");
            let found = tokio::time::timeout(Duration::from_secs(40), find(&link, &[at])).await.unwrap().unwrap();
            assert_eq!(smooth_core::torrent::read(&found).unwrap().files, t.files);

            let places: Vec<_> = t.files.iter().map(|f| f.0.as_ref().map(|p| to.join(p).to_string_lossy().into_owned())).collect();
            let sizes: Vec<u64> = t.files.iter().map(|f| f.1).collect();
            let said = Mutex::new(vec![]);
            let get = || async {
                tokio::time::timeout(Duration::from_secs(40), fetch(hex(&t.bytes), places.clone(), sizes.clone(), false, vec![at], &|t| said.lock().unwrap().push(t.clone()))).await.unwrap()
            };
            get().await.unwrap();
            let right = || std::fs::read(to.join("a.bin")).unwrap() == a && std::fs::read(to.join(r"sub\b.bin")).unwrap() == b;
            assert!(right());
            // Something else in the middle of it is found and fetched again.
            File::options().write(true).open(to.join("a.bin")).unwrap().seek_write(&[0; 50_000], 1 << 20).unwrap();
            assert!(!right());
            get().await.unwrap();
            assert!(right());
            // Another torrent than the one that was looked at is not touched.
            assert!(fetch(hex(&t.bytes), places.clone(), vec![1, 2], false, vec![at], &|_| {}).await.is_err());
        });
        drop(rt);
        let _ = std::fs::remove_dir_all(&root);
    }
}
