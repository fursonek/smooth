//! Blip 1.2 local DRPC, state version 1. Decode only fields used by the pill.
use prost::Message;
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    time::Duration,
};
use uds_windows::UnixStream;
type Result<T> = io::Result<T>;
#[derive(Clone, PartialEq, Message)]
struct Request {
    #[prost(uint64, tag = "1")]
    last: u64,
}
#[derive(Clone, PartialEq, Message)]
struct Response {
    #[prost(uint64, tag = "1")]
    id: u64,
    #[prost(message, optional, tag = "2")]
    state: Option<State>,
}
#[derive(Clone, PartialEq, Message)]
struct State {
    #[prost(int32, tag = "1")]
    version: i32,
    #[prost(message, optional, tag = "201")]
    auth: Option<Auth>,
    #[prost(message, optional, tag = "500")]
    users: Option<Users>,
    #[prost(map = "string, message", tag = "600")]
    transfers: HashMap<String, Transfer>,
}
#[derive(Clone, PartialEq, Message)]
struct Auth {
    #[prost(string, tag = "202")]
    user: String,
    #[prost(string, tag = "204")]
    device: String,
}
#[derive(Clone, PartialEq, Message)]
struct Users {
    #[prost(map = "string, message", tag = "1")]
    discovered: HashMap<String, User>,
}
#[derive(Clone, PartialEq, Message)]
struct User {
    #[prost(string, tag = "2")]
    name: String,
    #[prost(string, tag = "8")]
    id: String,
    #[prost(map = "string, message", tag = "7")]
    devices: HashMap<String, Device>,
}
#[derive(Clone, PartialEq, Message)]
struct Device {
    #[prost(string, tag = "1")]
    id: String,
    #[prost(string, tag = "3")]
    name: String,
    #[prost(bool, tag = "6")]
    own: bool,
}
#[derive(Clone, PartialEq, Message)]
struct Peer {
    #[prost(string, tag = "1")]
    user: String,
    #[prost(string, tag = "2")]
    device: String,
}
#[derive(Clone, PartialEq, Message)]
struct Stats {
    #[prost(double, tag = "1")]
    kbps: f64,
}
#[derive(Clone, PartialEq, Message)]
struct Timestamp {
    #[prost(int64, tag = "1")]
    seconds: i64,
    #[prost(int32, tag = "2")]
    nanos: i32,
}
#[derive(Clone, PartialEq, Message)]
struct Transfer {
    #[prost(string, tag = "501")]
    destination: String,
    #[prost(message, optional, tag = "1300")]
    updated: Option<Timestamp>,
    #[prost(bool, tag = "1000")]
    dismissed: bool,
    #[prost(message, optional, tag = "200")]
    peer: Option<Peer>,
    #[prost(int32, tag = "700")]
    direction: i32,
    #[prost(message, optional, tag = "1200")]
    stats: Option<Stats>,
    #[prost(int32, tag = "800")]
    status: i32,
    #[prost(int64, tag = "1100")]
    progress: i64,
    #[prost(message, optional, tag = "400")]
    archive: Option<Archive>,
    #[prost(message, optional, tag = "600")]
    local: Option<Failure>,
    #[prost(message, optional, tag = "601")]
    remote: Option<Failure>,
}
#[derive(Clone, PartialEq, Message)]
struct Failure {
    #[prost(bool, tag = "4")]
    fatal: bool,
}
#[derive(Clone, PartialEq, Message)]
struct Archive {
    #[prost(map = "string, string", tag = "2")]
    locations: HashMap<String, String>,
    #[prost(map = "string, message", tag = "1")]
    items: HashMap<String, Item>,
}
#[derive(Clone, PartialEq, Message)]
struct Item {
    #[prost(message, optional, tag = "1")]
    file: Option<Size>,
    #[prost(message, optional, tag = "4")]
    folder: Option<Size>,
}
#[derive(Clone, PartialEq, Message)]
struct Size {
    #[prost(int64, tag = "1")]
    bytes: i64,
}
#[derive(Clone, PartialEq, Message)]
struct Dispatch {
    #[prost(message, optional, tag = "1")]
    event: Option<Envelope>,
}
#[derive(Clone, PartialEq, Message)]
struct Envelope {
    #[prost(string, tag = "1")]
    url: String,
    #[prost(bytes, tag = "2")]
    value: Vec<u8>,
}
#[derive(Clone, PartialEq, Message)]
struct Action {
    #[prost(string, tag = "1")]
    id: String,
    #[prost(message, optional, tag = "2")]
    peer: Option<Peer>,
}
#[derive(Clone, PartialEq, Message)]
struct Content {
    #[prost(string, tag = "1")]
    id: String,
    #[prost(string, repeated, tag = "2")]
    paths: Vec<String>,
}

fn invalid() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}
fn number(r: &mut impl Read) -> Result<u64> {
    let mut b = [0; 10];
    for i in 0..10 {
        r.read_exact(&mut b[i..=i])?;
        if b[i] < 128 {
            return prost::encoding::decode_varint(&mut &b[..=i]).map_err(|_| invalid());
        }
    }
    Err(invalid())
}
fn call(method: &str, payload: &[u8]) -> Result<Vec<u8>> {
    let mut socket = UnixStream::connect(std::env::temp_dir().join("net.blip.desktop").join("sock"))?;
    let timeout = Some(Duration::from_secs(5));
    socket.set_read_timeout(if method.ends_with("GetState") && !payload.is_empty() { Some(Duration::from_secs(60)) } else { timeout })?;
    socket.set_write_timeout(timeout)?;
    let mut request = vec![];
    for (control, id, data) in [(3, 1, method.as_bytes()), (5, 2, payload), (13, 3, &[][..])] {
        request.extend([control, 1, id]);
        prost::encoding::encode_varint(data.len() as u64, &mut request);
        request.extend(data);
    }
    socket.write_all(&request)?;
    let mut out = vec![];
    loop {
        let mut c = [0];
        socket.read_exact(&mut c)?;
        if c[0] >> 1 != 2 || number(&mut socket)? != 1 {
            return Err(invalid());
        }
        number(&mut socket)?;
        let n = number(&mut socket)?;
        let start = out.len();
        if n > 16 * 1024 * 1024 - start as u64 {
            return Err(invalid());
        }
        out.resize(start + n as usize, 0);
        socket.read_exact(&mut out[start..])?;
        if c[0] & 1 != 0 {
            return Ok(out);
        }
    }
}
fn read(last: u64) -> Result<(u64, State)> {
    decode_state(&call("/rpc.Service/GetState", &Request { last }.encode_to_vec())?)
}
fn decode_state(bytes: &[u8]) -> Result<(u64, State)> {
    let msg = Response::decode(bytes).map_err(|_| invalid())?;
    let s = msg.state.filter(|s| s.version == 1).ok_or_else(invalid)?;
    if !s.auth.as_ref().is_some_and(|a| !a.user.is_empty() && !a.device.is_empty()) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok((msg.id, s))
}
fn state() -> Result<State> {
    Ok(read(0)?.1)
}
fn dispatch(name: &str, body: impl Message) -> Result<()> {
    let event = Envelope { url: format!("type.googleapis.com/event.Transfer{name}"), value: body.encode_to_vec() };
    call("/rpc.Service/Dispatch", &Dispatch { event: Some(event) }.encode_to_vec())?;
    Ok(())
}
pub struct Recipient {
    pub name: String,
    peer: Peer,
}
pub fn devices() -> Result<Vec<Recipient>> {
    let s = state()?;
    let auth = s.auth.filter(|a| !a.user.is_empty() && !a.device.is_empty()).ok_or_else(invalid)?;
    let user = s.users.ok_or_else(invalid)?.discovered.into_values().find(|u| u.id == auth.user).ok_or_else(invalid)?;
    let mut list: Vec<_> =
        user.devices.into_values().filter(|d| !d.own && !d.id.is_empty() && d.id != auth.device).map(|d| Recipient { name: d.name, peer: Peer { user: auth.user.clone(), device: d.id } }).collect();
    list.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(list)
}
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Waiting,
    Sending(i64, i64),
    Paused,
    Sent,
    Cancelled,
    Failed,
}
impl Transfer {
    fn status(&self) -> Status {
        if self.status == 8 {
            return Status::Sent;
        }
        if self.status == 9 {
            return Status::Cancelled;
        }
        if [&self.local, &self.remote].iter().any(|e| e.as_ref().is_some_and(|e| e.fatal)) {
            return Status::Failed;
        }
        match self.status {
            5 => {
                let total = self.archive.iter().flat_map(|a| a.items.values()).filter_map(|i| i.file.as_ref().or(i.folder.as_ref())).fold(0i64, |n, f| n.saturating_add(f.bytes));
                Status::Sending(self.progress, total)
            }
            6 => Status::Paused,
            _ => Status::Waiting,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Cancel,
    Accept,
    Decline,
    Pause,
    Resume,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub paths: Vec<String>,
    pub managed: bool,
    pub updated: (i64, i32),
    pub id: String,
    pub name: String,
    pub title: String,
    pub incoming: bool,
    pub dismissed: bool,
    pub invite: bool,
    pub status: Status,
    pub rate: u64,
}
impl Row {
    pub fn active(&self) -> bool {
        matches!(self.status, Status::Waiting | Status::Paused | Status::Sending(..))
    }
    pub fn allows(&self, c: Control) -> bool {
        if !self.managed {
            return false;
        }
        match c {
            Control::Accept | Control::Decline => self.invite,
            Control::Cancel => self.active() && !self.invite,
            Control::Pause => matches!(self.status, Status::Sending(..)),
            Control::Resume => self.status == Status::Paused,
        }
    }
}
fn local_path(destination: &str, location: &str) -> Option<String> {
    use std::path::{Component, Path, Prefix};
    let path = if let Some(name) = location.strip_prefix("downloads://") {
        if name.contains(['/', '\\', ':']) || !matches!(Path::new(name).components().next(), Some(Component::Normal(_))) {
            return None;
        }
        Path::new(destination).join(name)
    } else {
        Path::new(location).to_owned()
    };
    if !path.is_absolute()
        || !matches!(path.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(),Prefix::Disk(_)))
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return None;
    }
    Some(path.to_str()?.to_owned())
}
fn rows(s: &State) -> Vec<Row> {
    let Some(auth) = &s.auth else { return vec![] };
    let users = s.users.as_ref().map(|u| &u.discovered);
    s.transfers
        .iter()
        .filter_map(|(id, t)| {
            let peer = t.peer.as_ref()?;
            if !matches!(t.direction, 1 | 2) || !(2..=9).contains(&t.status) {
                return None;
            }
            let user = users.and_then(|u| u.get(&peer.user).or_else(|| u.values().find(|v| v.id == peer.user)));
            let device = user.and_then(|u| u.devices.values().find(|d| d.id == peer.device && !d.own));
            let managed = peer.user == auth.user && peer.device != auth.device && device.is_some();
            let name = if peer.user == auth.user { device.map(|d| d.name.as_str()).unwrap_or("Device") } else { user.map(|u| u.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("Contact") };
            let incoming = t.direction == 1;
            let items = t.archive.as_ref().map(|a| &a.items);
            let title = match items {
                Some(m) if m.len() == 1 => m.keys().next()?.rsplit(['/', '\\']).find(|x| !x.is_empty()).unwrap_or("File").to_string(),
                Some(m) if !m.is_empty() => format!("{} items", m.len()),
                _ => "Files".into(),
            };
            let mut paths = Vec::new();
            if !incoming || t.status == 8 {
                if let Some(a) = &t.archive {
                    paths.extend(a.locations.values().filter_map(|s| local_path(&t.destination, s)));
                    paths.sort();
                    paths.dedup();
                }
            }
            Some(Row {
                paths,
                updated: t.updated.as_ref().map_or((0, 0), |v| (v.seconds, v.nanos)),
                id: id.clone(),
                title,
                managed,
                name: name.to_owned(),
                incoming,
                dismissed: t.dismissed,
                invite: incoming && matches!(t.status, 2 | 3),
                status: t.status(),
                rate: t.stats.as_ref().map_or(0, |v| (v.kbps * 125.) as u64),
            })
        })
        .collect()
}
pub fn snapshot(last: u64) -> Result<(u64, Vec<Row>)> {
    let (id, s) = read(last)?;
    Ok((id, rows(&s)))
}
/// Dismiss just this transfer's window. This does not answer the invitation.
pub fn dismiss(id: String) -> Result<()> {
    dispatch("Dismiss", Action { id, peer: None })
}
pub fn control(id: String, c: Control) -> Result<()> {
    apply(&state()?, id, c, dispatch)
}
fn apply(s: &State, id: String, c: Control, mut emit: impl FnMut(&str, Action) -> Result<()>) -> Result<()> {
    if !rows(s).iter().any(|r| r.id == id && r.allows(c)) {
        return Err(invalid());
    }
    let event = match c {
        Control::Cancel => "CancellationRequested",
        Control::Pause => "PauseRequested",
        Control::Resume => "Resume",
        Control::Accept => "AcceptanceRequested",
        Control::Decline => "DeclineRequested",
    };
    let action = Action { id, peer: None };
    emit(event, action.clone())?;
    if c == Control::Accept {
        let _ = emit("Dismiss", action);
    }
    Ok(())
}
pub fn send(target: &Recipient, paths: Vec<String>, id: String) -> Result<()> {
    if paths.is_empty() || paths.iter().any(|p| !std::path::Path::new(p).exists()) {
        return Err(invalid());
    }
    if !devices()?.iter().any(|d| d.peer == target.peer) {
        return Err(invalid());
    }
    let action = Action { id: id.clone(), peer: Some(target.peer.clone()) };
    let bare = Action { id: id.clone(), peer: None };
    dispatch("CreateRequested", action.clone())?;
    let start = dispatch("AddContentRequested", Content { id: id.clone(), paths }).and_then(|_| dispatch("InviteRequested", action));
    let _ = dispatch("Dismiss", bare.clone());
    start
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_and_login_are_checked_before_dispatch() {
        for (version, kind) in [(2, io::ErrorKind::InvalidData), (1, io::ErrorKind::PermissionDenied)] {
            let response = Response { id: 1, state: Some(State { version, ..Default::default() }) };
            assert_eq!(decode_state(&response.encode_to_vec()).unwrap_err().kind(), kind);
        }
    }
    #[test]
    fn only_pending_invitations_from_my_other_devices_allow_responses() {
        let mut s = State { version: 1, auth: Some(Auth { user: "me".into(), device: "pc".into() }), ..Default::default() };
        let device = Device { id: "phone".into(), name: "Phone".into(), ..Default::default() };
        let user = User { name: String::new(), id: "me".into(), devices: HashMap::from([("phone".into(), device)]) };
        s.users = Some(Users { discovered: HashMap::from([("me".into(), user)]) });
        let mut t = Transfer { direction: 1, status: 3, peer: Some(Peer { user: "me".into(), device: "phone".into() }), ..Default::default() };
        for (control, expected) in [(Control::Accept, vec!["AcceptanceRequested", "Dismiss"]), (Control::Decline, vec!["DeclineRequested"])] {
            s.transfers.insert("invite".into(), t.clone());
            let mut seen = vec![];
            apply(&s, "invite".into(), control, |event, action| {
                assert_eq!(action.id, "invite");
                seen.push(event.to_owned());
                Ok(())
            })
            .unwrap();
            assert_eq!(seen, expected);
        }
        for (direction, status, user) in [(2, 3, "me"), (1, 5, "me"), (1, 3, "other"), (1, 9, "me")] {
            t.direction = direction;
            t.status = status;
            t.peer.as_mut().unwrap().user = user.into();
            s.transfers.insert("invite".into(), t.clone());
            assert!(apply(&s, "invite".into(), Control::Accept, |_, _| panic!("must not dispatch")).is_err());
        }
    }
    #[test]
    fn downloads_keep_the_actual_name_and_reject_nonlocal_paths() {
        assert_eq!(local_path(r"C:\Downloads", "downloads://Photo (2).jpg").as_deref(), Some(r"C:\Downloads\Photo (2).jpg"));
        for bad in ["downloads://../file", "downloads://D:other", "downloads://", "https://example.org", r"\\server\file"] {
            assert!(local_path(r"C:\Downloads", bad).is_none());
        }
    }
    #[test]
    fn confirmed_only() {
        assert_eq!(Transfer { status: 5, progress: 100, ..Default::default() }.status(), Status::Sending(100, 0));
        assert_eq!(Transfer { status: 8, ..Default::default() }.status(), Status::Sent);
    }
    #[test]
    fn progress_and_cancellation_come_from_the_engine() {
        let file = Item { file: Some(Size { bytes: 1024 }), folder: None };
        let mut t = Transfer { status: 5, progress: 512, archive: Some(Archive { locations: Default::default(), items: HashMap::from([("sample".into(), file)]) }), ..Default::default() };
        assert_eq!(t.status(), Status::Sending(512, 1024));
        t.status = 9;
        assert_eq!(t.status(), Status::Cancelled);
    }
    #[test]
    fn malformed_frame_lengths_fail() {
        assert!(number(&mut &[255u8; 10][..]).is_err());
        assert!(number(&mut &[128u8][..]).is_err());
    }
    #[test]
    #[ignore]
    fn installed() {
        let d = devices().unwrap();
        println!("devices {}", d.len());
    }
}
