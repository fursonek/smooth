// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Send-only peer discovery (`Looking`) and outgoing delivery orchestrator (`Sending`).

use crate::beacon::Beacon;
use crate::events::Events;
use crate::mdns::Browser;
use crate::netif;
use crate::sender::{self, DeliverError, Outcome, OutgoingFile, ProbeError, SendWatch, SERVICE_TYPE};
use std::collections::{HashMap, HashSet};
use std::net::Ipv6Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_rustls::rustls::{pki_types::CertificateDer, ClientConfig};

pub const PEER_SILENCE: Duration = Duration::from_secs(20);
pub const PROBE_PAUSE: Duration = Duration::from_secs(2);
pub const UNWILLING_PAUSE: Duration = Duration::from_secs(10);
pub const DISCOVER_WARMUP_RETRY: Duration = Duration::from_millis(150);
pub const REPULSE_PROBE_WAIT: Duration = Duration::from_millis(3500);
pub const UNREACHABLE_BACKOFF: [Duration; 4] = [
    Duration::from_secs(2),
    Duration::from_secs(8),
    Duration::from_secs(20),
    Duration::from_secs(60),
];
pub const FOLLOW_DURATION: Duration = Duration::from_secs(15);
pub const BEACON_REPULSE_COOLDOWN: Duration = Duration::from_secs(15);
pub const WAKE_ANSWER_WAIT: Duration = Duration::from_secs(8);
pub const WAKE_RETRIES: u8 = 2;
const PEER_CHANGE_COOLDOWN: Duration = Duration::from_secs(60);
const MAX_LOST_CERTS: usize = 32;
pub const POST_SEND_HOLD: Duration = Duration::from_secs(8);
pub const BEACON_YIELD_AFTER: Duration = Duration::from_secs(3);
pub const BEACON_RESUME_AFTER: Duration = Duration::from_secs(5);
const PRE_ASK_RETRY_WINDOW: Duration = Duration::from_secs(12);
const PRE_ASK_RETRY_WAIT: Duration = Duration::from_millis(1500);
const PRE_ASK_POST_REPULSE_GRACE: Duration = Duration::from_secs(4);
const PRE_ASK_MAX_REFUSED_RETRIES: u32 = 12;
const ROTATION_SEND_DEADLINE: Duration = Duration::from_secs(35);
pub const ROTATION_RETRY: Duration = Duration::from_millis(1800);

fn pre_ask_retry_wait(pulsed: bool) -> Duration {
    if pulsed {
        REPULSE_PROBE_WAIT
    } else {
        PRE_ASK_RETRY_WAIT
    }
}

fn extend_retry_deadline(
    current: Instant,
    now: Instant,
    pulsed: bool,
    hard_deadline: Instant,
) -> Instant {
    if !pulsed {
        return current.min(hard_deadline);
    }
    current
        .max(now + REPULSE_PROBE_WAIT + PRE_ASK_POST_REPULSE_GRACE)
        .min(hard_deadline)
}

pub fn is_rotation_error(detail: &str) -> bool {
    const CODES: [&str; 7] = [
        "os error 10049",
        "os error 10051",
        "os error 10053",
        "os error 10065",
        "os error 99)",
        "os error 101)",
        "os error 113)",
    ];
    CODES.iter().any(|c| detail.contains(c)) || detail.contains("not valid in its context")
}

#[derive(Clone, Debug)]
pub struct DiscoveredPeer {
    pub id: String,
    pub target_id: String,
    pub name: String,
    pub model: Option<String>,
    pub address: String,
}

#[derive(Clone)]
struct Peer {
    address: Ipv6Addr,
    port: u16,
    name: Option<String>,
    model: Option<String>,
    route: sender::Route,
    target_id: String,
    heard: Instant,
    verified_at: Option<Instant>,
    superseded: bool,
    certificate: Option<CertificateDer<'static>>,
    probing: bool,
    next_probe: Instant,
    shy: bool,
    fail_count: u32,
}

impl Peer {
    fn invalidate(&mut self, now: Instant) -> bool {
        let visible = self.name.take().is_some();
        self.model = None;
        self.target_id = format!("airdrop:{}", uuid::Uuid::new_v4());
        self.certificate = None;
        self.verified_at = None;
        self.superseded = false;
        self.probing = false;
        self.shy = false;
        self.fail_count = 0;
        self.next_probe = now;
        visible
    }

    fn refresh(
        &mut self,
        address: Ipv6Addr,
        port: u16,
        heard: Instant,
    ) -> (bool, Option<CertificateDer<'static>>) {
        let changed = (self.address, self.port) != (address, port);
        let returned = self.superseded && heard > self.heard;
        self.heard = heard;
        if !changed && !returned {
            return (false, None);
        }
        self.address = address;
        self.port = port;
        let cert = self.certificate.take();
        (self.invalidate(heard), cert)
    }
}

struct SelectedPeer {
    key: String,
    endpoint: (Ipv6Addr, u16),
    certificate: CertificateDer<'static>,
    route: sender::Route,
}

struct Inner {
    peers: HashMap<String, Peer>,
    shy_said: usize,
    hold_until: HashMap<String, Instant>,
    last_upload: Option<Instant>,
    beacon: Option<Arc<Beacon>>,
    beacon_held: bool,
    last_upload_end: Instant,
    last_repulse: Option<Instant>,
    began: Option<Instant>,
    wake_check_at: Option<Instant>,
    wake_answered: bool,
    wake_after_loss: bool,
    wake_retries: u8,
    lost_certs: HashSet<Vec<u8>>,
    own: Option<Ipv6Addr>,
    addr_gen: u64,
    transfers: HashMap<String, std::sync::Weak<SendWatch>>,
    pulse_gen: u64,
}

impl Inner {
    fn new() -> Self {
        Inner {
            peers: HashMap::new(),
            shy_said: 0,
            hold_until: HashMap::new(),
            last_upload: None,
            beacon: None,
            beacon_held: false,
            last_upload_end: Instant::now(),
            last_repulse: None,
            began: None,
            wake_check_at: None,
            wake_answered: false,
            wake_after_loss: false,
            wake_retries: 0,
            lost_certs: HashSet::new(),
            own: None,
            addr_gen: 0,
            transfers: HashMap::new(),
            pulse_gen: 0,
        }
    }

    fn want_beacon_held(&mut self, now: Instant) -> bool {
        let outbound = self.transfer_since();
        let sending = self.hold_until.values().any(|&t| now < t);
        let active_for = outbound.map(|s| now.saturating_since(s));
        if active_for.is_some() {
            self.last_upload_end = now;
        }
        if let Some(d) = active_for {
            self.beacon_held || d >= BEACON_YIELD_AFTER
        } else if sending {
            false
        } else if self.beacon_held {
            now.duration_since(self.last_upload_end) < BEACON_RESUME_AFTER
        } else {
            false
        }
    }

    fn transfer_since(&self) -> Option<Instant> {
        self.transfers
            .values()
            .filter_map(|w| w.upgrade()?.upload_started.get().copied())
            .min()
    }

    fn uploading(&self, now: Instant) -> bool {
        self.transfer_since().is_some()
            || self
                .last_upload
                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(750))
    }

    fn probe_budget(&self, now: Instant) -> usize {
        if self.uploading(now) {
            return 0;
        }
        let limit: usize = if crate::control::pressure() {
            1
        } else if self.transfers.is_empty() {
            4
        } else {
            2
        };
        limit.saturating_sub(self.peers.values().filter(|p| p.probing).count())
    }

    fn endpoint(&self, certificate: &CertificateDer<'_>) -> Option<(Ipv6Addr, u16)> {
        self.peers
            .values()
            .filter(|p| !p.superseded && p.certificate.as_ref() == Some(certificate))
            .max_by_key(|p| {
                (
                    crate::control::confidence(p.heard.elapsed(), p.fail_count, p.shy, true),
                    p.heard,
                )
            })
            .map(|p| (p.address, p.port))
    }

    fn fresh_endpoint(
        &self,
        certificate: &CertificateDer<'_>,
        failed: (Ipv6Addr, u16),
        since: Instant,
    ) -> Option<(Ipv6Addr, u16)> {
        self.peers
            .values()
            .filter(|p| {
                !p.superseded
                    && p.certificate.as_ref() == Some(certificate)
                    && ((p.address, p.port) != failed
                        || p.verified_at.is_some_and(|t| t > since))
            })
            .max_by_key(|p| {
                (
                    crate::control::confidence(p.heard.elapsed(), p.fail_count, p.shy, true),
                    p.heard,
                )
            })
            .map(|p| (p.address, p.port))
    }

    fn publish(&mut self, key: &str, identity: sender::ReceiverIdentity, events: &Events) {
        let heard = self.peers[key].heard;
        let previous = self
            .peers
            .iter()
            .find(|(k, p)| k.as_str() != key && p.certificate.as_ref() == Some(&identity.certificate))
            .map(|(k, p)| (k.clone(), p.heard));
        if let Some((old, last)) = previous {
            if last >= heard {
                self.peers.get_mut(key).unwrap().superseded = true;
                return;
            }
            let p = self.peers.get_mut(&old).unwrap();
            p.superseded = true;
            p.name = None;
            p.certificate = None;
            p.verified_at = None;
            events.say("peer_gone", serde_json::json!({"id": old, "superseded": true}));
        }
        let cleared_loss = !self.lost_certs.is_empty()
            && self.lost_certs.remove(identity.certificate.as_ref())
            && self.lost_certs.is_empty();
        if cleared_loss {
            self.wake_after_loss = false;
        }
        let p = self.peers.get_mut(key).unwrap();
        p.certificate = Some(identity.certificate);
        p.verified_at = Some(Instant::now());
        p.name = Some(identity.name);
        p.model = identity.model;
        p.route = identity.route;
        if !p.model.as_deref().is_some_and(|m| m.contains("Mac")) {
            self.wake_answered = true;
        }
        events.say(
            "peer",
            serde_json::json!({
                "id": key,
                "targetId": p.target_id,
                "name": p.name,
                "model": p.model,
                "address": p.address.to_string(),
            }),
        );
    }

    fn has_pending_peer(&self) -> bool {
        self.peers
            .values()
            .any(|p| !p.superseded && p.name.is_none())
    }

    fn record_lost_cert(&mut self, cert: Option<CertificateDer<'static>>) {
        if self.beacon.as_ref().is_some_and(|b| !b.on) || self.lost_certs.len() >= MAX_LOST_CERTS {
            return;
        }
        if let Some(cert) = cert {
            self.lost_certs.insert(cert.as_ref().to_vec());
        }
    }

    fn remove_peer(&mut self, key: &str) -> bool {
        let Some(p) = self.peers.remove(key).filter(|p| p.name.is_some()) else {
            return false;
        };
        self.record_lost_cert(p.certificate);
        true
    }

    fn probe_is_current(
        &self,
        addr_gen: u64,
        key: &str,
        target_id: &str,
        address: Ipv6Addr,
        port: u16,
    ) -> bool {
        self.addr_gen == addr_gen
            && self.peers.get(key).is_some_and(|p| {
                p.target_id == target_id
                    && p.address == address
                    && p.port == port
                    && !p.superseded
            })
    }

    fn observe_epoch(&mut self, seen: &mut Option<u64>, epoch: u64, now: Instant) -> bool {
        if seen.replace(epoch).is_some_and(|old| old != epoch) {
            self.note_external_repulse(now);
            return true;
        }
        false
    }

    fn note_external_repulse(&mut self, now: Instant) {
        self.last_repulse = Some(now);
        self.lost_certs.clear();
        if self.wake_after_loss
            || (self.wake_retries == 1
                && self.peers.values().any(|p| p.name.is_some())
                && !self.has_pending_peer())
        {
            self.wake_after_loss = false;
            self.wake_retries = 0;
            self.wake_check_at = None;
        }
    }

    fn take_external_repulse(&mut self, now: Instant) -> Option<Arc<Beacon>> {
        if self.beacon_held
            || self
                .last_repulse
                .is_some_and(|t| now.duration_since(t) < BEACON_REPULSE_COOLDOWN)
        {
            return None;
        }
        let b = self.beacon.clone().filter(|b| b.on)?;
        self.note_external_repulse(now);
        Some(b)
    }

    fn take_pre_nrpa_repulse(&mut self, now: Instant, due: bool) -> Option<Arc<Beacon>> {
        let active_send = self.transfers.values().any(|w| w.strong_count() > 0);
        if !due || active_send || self.uploading(now) || self.hold_until.values().any(|&t| now < t)
        {
            return None;
        }
        self.take_external_repulse(now)
    }

    fn selected(&self, id: &str) -> Option<SelectedPeer> {
        let (key, peer) = if id.starts_with("airdrop:") {
            self.peers.iter().find(|(_, p)| p.target_id == id)?
        } else if let Some(pair) = self.peers.get_key_value(id) {
            pair
        } else {
            let needle = id.to_ascii_lowercase();
            self.peers.iter().find(|(_, p)| {
                !p.superseded
                    && p.name
                        .as_deref()
                        .is_some_and(|n| n.to_ascii_lowercase().contains(&needle))
            })?
        };
        Some(SelectedPeer {
            key: key.clone(),
            endpoint: (peer.address, peer.port),
            route: peer.route.clone(),
            certificate: peer.certificate.clone()?,
        })
    }

    fn list_named(&self) -> Vec<DiscoveredPeer> {
        self.peers
            .iter()
            .filter_map(|(k, p)| {
                let name = p.name.as_ref()?.clone();
                if p.superseded || p.certificate.is_none() {
                    return None;
                }
                Some(DiscoveredPeer {
                    id: k.clone(),
                    target_id: p.target_id.clone(),
                    name,
                    model: p.model.clone(),
                    address: p.address.to_string(),
                })
            })
            .collect()
    }

    fn may_wake_again(&self, now: Instant) -> bool {
        !self.uploading(now)
            && !self.hold_until.values().any(|&t| now < t)
            && self
                .began
                .is_some_and(|t| now.duration_since(t) >= BEACON_REPULSE_COOLDOWN)
    }

    fn set_beacon(&mut self, beacon: Arc<Beacon>) -> Option<u64> {
        let epoch = beacon.on.then(|| beacon.epoch());
        if epoch.is_some() {
            self.expect_answer(Instant::now());
        } else {
            self.lost_certs.clear();
        }
        self.beacon = Some(beacon);
        epoch
    }

    fn expect_answer(&mut self, now: Instant) {
        self.wake_check_at = Some(now + WAKE_ANSWER_WAIT);
        self.wake_answered = false;
        self.wake_retries = WAKE_RETRIES;
        self.wake_after_loss = false;
        self.lost_certs.clear();
    }

    fn peer_change(&mut self, now: Instant, lost_named: bool) {
        let has_named = self.peers.values().any(|p| p.name.is_some());
        if !has_named && !lost_named {
            return;
        }
        if self.wake_retries != 0 {
            self.wake_after_loss |= lost_named;
            return;
        }
        let due = now + BEACON_REPULSE_COOLDOWN;
        self.wake_check_at = Some(
            self.last_repulse
                .map_or(due, |t| due.max(t + PEER_CHANGE_COOLDOWN)),
        );
        self.wake_retries = 1;
        self.wake_after_loss = lost_named;
    }

    fn wake_unanswered(&mut self, now: Instant) -> bool {
        let Some(check) = self.wake_check_at else {
            return false;
        };
        if self.wake_retries == 0 || now < check {
            return false;
        }
        let busy = self.beacon_held || self.hold_until.values().any(|&t| now < t);
        if busy {
            if !self.wake_after_loss {
                self.wake_retries = 0;
            }
            return false;
        }
        let answered = self.peers.values().any(|p| p.name.is_some());
        let pending = self.has_pending_peer();
        let resolved = self.wake_answered || self.wake_retries < WAKE_RETRIES;
        if answered && !pending && !self.wake_after_loss && resolved {
            self.wake_retries = 0;
            return false;
        }
        let wait = if answered {
            BEACON_REPULSE_COOLDOWN
        } else {
            WAKE_ANSWER_WAIT
        };
        if answered && self.wake_retries == WAKE_RETRIES && now < check + (wait - WAKE_ANSWER_WAIT) {
            return false;
        }
        if self.last_repulse.is_some_and(|t| now < t + wait) {
            return false;
        }
        self.wake_retries -= 1;
        self.wake_after_loss = false;
        self.lost_certs.clear();
        let multiplier = if self.peers.is_empty() { 2 } else { 1 };
        self.wake_check_at = Some(now + WAKE_ANSWER_WAIT * multiplier);
        true
    }
}

trait InstantExt {
    fn saturating_since(self, earlier: Instant) -> Duration;
}

impl InstantExt for Instant {
    fn saturating_since(self, earlier: Instant) -> Duration {
        self.saturating_duration_since(earlier)
    }
}

pub struct Looking {
    events: Arc<Events>,
    tls: Arc<ClientConfig>,
    wanted: Arc<AtomicBool>,
    scope: Option<u32>,
    inner: Arc<Mutex<Inner>>,
    stop_tx: Option<watch::Sender<bool>>,
    task: Option<JoinHandle<()>>,
}

impl Looking {
    pub fn new(events: Arc<Events>, tls: Arc<ClientConfig>) -> Self {
        Looking {
            events,
            tls,
            wanted: Arc::new(AtomicBool::new(false)),
            scope: None,
            inner: Arc::new(Mutex::new(Inner::new())),
            stop_tx: None,
            task: None,
        }
    }

    pub fn peers(&self) -> Vec<DiscoveredPeer> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .list_named()
    }

    fn peer(&self, certificate: &CertificateDer<'_>) -> Option<(Ipv6Addr, u16)> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .endpoint(certificate)
    }

    pub fn keep_alive(&self, key: &str, dur: Duration) {
        if key.is_empty() {
            return;
        }
        let deadline = Instant::now() + dur;
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let entry = g.hold_until.entry(key.to_string()).or_insert(deadline);
        if deadline > *entry {
            *entry = deadline;
        }
    }

    pub fn local_address_changed(&self, address: Ipv6Addr) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.own == Some(address) {
            return;
        }
        g.own = Some(address);
        g.addr_gen += 1;
        let now = Instant::now();
        for p in g.peers.values_mut() {
            if p.name.is_none() {
                p.fail_count = 0;
                p.next_probe = now;
            }
        }
    }

    pub fn addr_gen(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .addr_gen
    }

    pub fn release_hold(&self, key: &str) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .hold_until
            .remove(key);
    }

    pub fn invalidate_certificate(&self, key: &str, stale: &CertificateDer<'_>) -> bool {
        let gone = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(p) = g.peers.get_mut(key) else {
                return false;
            };
            if p.certificate.as_ref() != Some(stale) {
                return false;
            }
            p.invalidate(Instant::now())
        };
        if gone {
            self.events.say("peer_gone", serde_json::json!({"id": key}));
        }
        gone
    }

    pub fn repulse_beacon(&self, reason: &str) -> bool {
        let beacon = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.transfer_since().is_some() {
                return false;
            }
            let Some(b) = g.take_external_repulse(Instant::now()) else {
                return false;
            };
            b
        };
        if beacon.repulse() {
            forget_failures(&self.inner);
            log::info!("Bluetooth beacon re-pulsed ({reason})");
            true
        } else {
            false
        }
    }

    pub async fn link(&mut self, scope: Option<u32>) {
        self.halt().await;
        self.scope = scope;
        if scope.is_some() && self.wanted.load(Ordering::Acquire) {
            self.begin();
        }
    }

    pub async fn look(&mut self, on: bool) {
        if on == self.wanted.load(Ordering::Acquire) {
            if on
                && self
                    .inner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .may_wake_again(Instant::now())
                && self.repulse_beacon("look_again")
            {
                self.inner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .expect_answer(Instant::now());
            }
            return;
        }
        self.wanted.store(on, Ordering::Release);
        if on {
            if self.scope.is_some() {
                self.begin();
            }
        } else {
            self.halt().await;
        }
    }

    fn begin(&mut self) {
        let Some(scope) = self.scope else { return };
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).began = Some(Instant::now());
        let (stop_tx, stop_rx) = watch::channel(false);
        self.stop_tx = Some(stop_tx);
        let events = self.events.clone();
        let tls = self.tls.clone();
        let inner = self.inner.clone();
        self.task = Some(tokio::spawn(async move {
            run_looking(scope, stop_rx, events, tls, inner).await;
        }));
    }

    async fn halt(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(true);
            if let Some(t) = self.task.take() {
                let mut t = t;
                if tokio::time::timeout(Duration::from_secs(3), &mut t)
                    .await
                    .is_err()
                {
                    t.abort();
                    let _ = t.await;
                }
            }
            release_search_beacon(&self.inner).await;
            let named: Vec<String> = {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                let list: Vec<String> = g
                    .peers
                    .iter()
                    .filter(|(_, p)| p.name.is_some())
                    .map(|(k, _)| k.clone())
                    .collect();
                g.peers.clear();
                g.shy_said = 0;
                list
            };
            for key in named {
                self.events.say("peer_gone", serde_json::json!({"id": key}));
            }
            self.events
                .say("unwilling", serde_json::json!({"count": 0}));
            self.events.say("looking", serde_json::json!({"on": false}));
        }
    }
}

fn say_shy(events: &Events, inner: &Arc<Mutex<Inner>>, shy: usize) {
    let changed = {
        let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
        if shy != g.shy_said {
            g.shy_said = shy;
            true
        } else {
            false
        }
    };
    if changed {
        events.say("unwilling", serde_json::json!({"count": shy}));
    }
}

fn yield_beacon(inner: &Arc<Mutex<Inner>>) {
    let now = Instant::now();
    let (beacon, want) = {
        let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
        let want = g.want_beacon_held(now);
        let Some(b) = g.beacon.clone() else { return };
        if want == g.beacon_held {
            return;
        }
        (b, want)
    };
    if beacon.hold(want) {
        inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .beacon_held = want;
        log::info!(
            "Bluetooth beacon {}",
            if want {
                "paused while transferring"
            } else {
                "resumed"
            }
        );
    }
}

fn rotate_before_nrpa(inner: &Arc<Mutex<Inner>>) -> bool {
    let now = Instant::now();
    let beacon = {
        let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
        let due = g
            .beacon
            .as_ref()
            .is_some_and(|b| b.needs_pre_nrpa_rotation(now));
        g.take_pre_nrpa_repulse(now, due)
    };
    if beacon.is_some_and(|b| b.repulse()) {
        log::info!("Bluetooth beacon rotating before NRPA expiry");
        return true;
    }
    false
}

fn wake_again_unanswered(inner: &Arc<Mutex<Inner>>) {
    let now = Instant::now();
    let beacon = {
        let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(b) = g.beacon.clone().filter(|b| b.on) else {
            return;
        };
        if !g.wake_unanswered(now) {
            return;
        }
        g.last_repulse = Some(now);
        b
    };
    if beacon.repulse() {
        forget_failures(inner);
        log::info!("Bluetooth beacon re-pulsed (no_answer)");
    }
}

async fn run_looking(
    scope: u32,
    mut stop_rx: watch::Receiver<bool>,
    events: Arc<Events>,
    tls: Arc<ClientConfig>,
    inner: Arc<Mutex<Inner>>,
) {
    let mut starting = tokio::task::spawn_blocking(|| Arc::new(Beacon::acquire(true)));
    let own = netif::link_local_address(scope);
    log::info!("looking: starting on scope={scope}, own={own:?}");
    inner.lock().unwrap_or_else(|e| e.into_inner()).own = own;
    let Some(mut browser) = crate::mdns::open_when_ready(&mut stop_rx, || {
        let cur_own = netif::link_local_address(scope).or(own);
        if cur_own != own {
            inner.lock().unwrap_or_else(|e| e.into_inner()).own = cur_own;
        }
        Browser::new(SERVICE_TYPE, scope, cur_own)
    })
    .await
    else {
        return;
    };
    log::info!("looking: mDNS browser ready on awdl0 (scope={scope})");

    let mut awaiting_beacon = true;
    let mut seen_beacon_epoch: Option<u64> = None;
    let mut retry_beacon = None::<Instant>;
    let mut beacon_failures = 0u32;
    let mut beacon_queued = false;
    let mut seen_pulse = 0;

    loop {
        let (own_now, uploading, pulse) = {
            let g = inner.lock().unwrap_or_else(|e| e.into_inner());
            (g.own, g.uploading(Instant::now()), g.pulse_gen)
        };
        if let Some(a) = own_now.filter(|a| Some(*a) != browser.own()) {
            let old = browser.own();
            browser.set_own(a, old);
        }
        if seen_pulse != pulse {
            seen_pulse = pulse;
            browser.reset_pacing();
        }
        if !uploading && !awaiting_beacon && retry_beacon.is_some_and(|t| Instant::now() >= t) {
            starting = tokio::task::spawn_blocking(|| Arc::new(Beacon::acquire(true)));
            awaiting_beacon = true;
            retry_beacon = None;
        }
        tokio::select! {
            result = &mut starting, if awaiting_beacon => {
                awaiting_beacon = false;
                let (on, reason) = match result {
                    Ok(beacon) => {
                        let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
                        let status = (beacon.on, beacon.said.clone());
                        seen_beacon_epoch = g.set_beacon(beacon);
                        status
                    }
                    Err(_) => (false, "beacon unavailable".to_string()),
                };
                let waiting = !on && crate::beacon::waits_for_room(&reason);
                events.say("looking", serde_json::json!({"on": true, "beacon": on, "waiting": waiting, "why": reason}));
                if on {
                    beacon_failures = 0;
                    browser.reset_pacing();
                } else {
                    beacon_failures = (beacon_failures + 1).min(4);
                    let pause = if waiting && beacon_failures == 1 { 3 } else { 5 << beacon_failures };
                    retry_beacon = Some(Instant::now() + Duration::from_secs(pause));
                }
                continue;
            }
            _ = browser.poll_during_transfer(uploading) => {}
            _ = stop_rx.changed() => break,
        }
        if *stop_rx.borrow() {
            break;
        }
        let restarted = {
            let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
            let epoch = g.beacon.as_ref().filter(|b| b.on).map(|b| b.epoch());
            epoch.is_some_and(|e| g.observe_epoch(&mut seen_beacon_epoch, e, Instant::now()))
        };
        if restarted {
            seen_pulse = forget_failures(&inner);
            browser.reset_pacing();
        }
        let queued = inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .beacon
            .as_ref()
            .is_some_and(|b| b.queued());
        if queued != beacon_queued {
            beacon_queued = queued;
            events.say(
                "looking",
                serde_json::json!({
                    "on": true,
                    "beacon": !queued,
                    "waiting": queued,
                    "why": if queued { "waiting for a free Bluetooth advertisement" } else { "" }
                }),
            );
        }
        let located: HashMap<String, (Ipv6Addr, u16, Instant)> = if browser.link_faulted() {
            HashMap::new()
        } else {
            browser
                .instances
                .recent_devices(PEER_SILENCE)
                .into_iter()
                .map(|(a, (heard, p))| (a.to_string(), (a, p, heard)))
                .collect()
        };
        reconcile(&located, scope, &stop_rx, &events, &tls, &inner);
        yield_beacon(&inner);
        if !uploading {
            if rotate_before_nrpa(&inner) {
                seen_pulse = forget_failures(&inner);
                browser.reset_pacing();
            }
            wake_again_unanswered(&inner);
        }
    }
    release_search_beacon(&inner).await;
}

async fn release_search_beacon(inner: &Arc<Mutex<Inner>>) {
    let (held, beacon) = {
        let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
        let held = std::mem::take(&mut g.beacon_held);
        g.lost_certs.clear();
        g.wake_retries = 0;
        g.wake_after_loss = false;
        g.wake_answered = false;
        g.wake_check_at = None;
        g.began = None;
        (held, g.beacon.take())
    };
    if let Some(b) = beacon {
        tokio::task::spawn_blocking(move || {
            if held {
                b.hold(false);
            }
            drop(b);
        })
        .await
        .ok();
    }
}

fn reconcile(
    located: &HashMap<String, (Ipv6Addr, u16, Instant)>,
    scope: u32,
    stop_rx: &watch::Receiver<bool>,
    events: &Arc<Events>,
    tls: &Arc<ClientConfig>,
    inner: &Arc<Mutex<Inner>>,
) {
    let now = Instant::now();
    let (gone, probes, shy) = {
        let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
        g.hold_until.retain(|_, &mut t| now < t);
        let held_keys: Vec<String> = g.hold_until.keys().cloned().collect();
        let mut effective = located.clone();
        for k in held_keys {
            if let std::collections::hash_map::Entry::Vacant(e) = effective.entry(k) {
                if let Some(p) = g.peers.get(e.key()) {
                    e.insert((p.address, p.port, p.heard));
                }
            }
        }
        let gone_keys: Vec<String> = g
            .peers
            .keys()
            .filter(|k| !effective.contains_key(*k))
            .cloned()
            .collect();
        let mut gone = Vec::new();
        for k in gone_keys {
            if g.remove_peer(&k) {
                gone.push(k);
            }
        }
        let budget = g.probe_budget(now);
        let mut probes = Vec::new();
        let mut added = false;
        for (key, &(address, port, heard)) in &effective {
            let p = g.peers.entry(key.clone()).or_insert_with(|| {
                added = true;
                log::info!("mdns: candidate peer discovered at {address}:{port} (scope={scope})");
                Peer {
                    address,
                    port,
                    name: None,
                    model: None,
                    route: sender::Route::default(),
                    target_id: format!("airdrop:{}", uuid::Uuid::new_v4()),
                    heard,
                    verified_at: None,
                    superseded: false,
                    certificate: None,
                    probing: false,
                    next_probe: now,
                    shy: false,
                    fail_count: 0,
                }
            });
            let (lost_named, cert) = p.refresh(address, port, heard);
            if budget > 0 && !p.superseded && p.name.is_none() && !p.probing && now >= p.next_probe
            {
                probes.push((key.clone(), p.target_id.clone(), address, port));
            }
            if lost_named {
                g.record_lost_cert(cert);
                gone.push(key.clone());
            }
        }
        probes.sort_unstable_by_key(|(key, ..)| {
            let p = &g.peers[key];
            let score = crate::control::confidence(
                now.saturating_duration_since(p.heard),
                p.fail_count,
                p.shy,
                false,
            );
            let waited = now.saturating_duration_since(p.next_probe).as_secs().min(60) as u32;
            (
                !g.hold_until.contains_key(key),
                std::cmp::Reverse(score + waited * 8),
                p.next_probe,
            )
        });
        probes.truncate(budget);
        for (key, ..) in &probes {
            if let Some(p) = g.peers.get_mut(key) {
                p.probing = true;
            }
        }
        if added || !gone.is_empty() {
            g.peer_change(now, !gone.is_empty());
        }
        let shy = g.peers.values().filter(|p| p.shy).count();
        (gone, probes, shy)
    };

    for key in gone {
        events.say("peer_gone", serde_json::json!({"id": key}));
    }
    say_shy(events, inner, shy);

    for (key, target_id, addr, port) in probes {
        let events = events.clone();
        let tls = tls.clone();
        let inner = inner.clone();
        let stop = stop_rx.clone();
        tokio::spawn(async move {
            let mut cancel = stop.clone();
            tokio::select! {
                _ = cancel.wait_for(|v| *v) => (),
                _ = probe_peer(key, target_id, addr, port, scope, stop, events, tls, inner) => (),
            }
        });
    }
}

fn probe_pause(p: &mut Peer, found: bool, shy: bool, pulsed: bool) -> Duration {
    if found || shy || pulsed {
        p.fail_count = 0;
        return if found {
            PROBE_PAUSE
        } else if shy {
            UNWILLING_PAUSE
        } else {
            REPULSE_PROBE_WAIT
        };
    }
    p.fail_count = p.fail_count.saturating_add(1);
    let i = (p.fail_count as usize - 1).min(UNREACHABLE_BACKOFF.len() - 1);
    UNREACHABLE_BACKOFF[i]
}

fn forget_failures(inner: &Arc<Mutex<Inner>>) -> u64 {
    let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
    g.pulse_gen = g.pulse_gen.wrapping_add(1);
    let due = Instant::now() + REPULSE_PROBE_WAIT;
    for p in g.peers.values_mut() {
        if p.name.is_none() {
            p.fail_count = 0;
            p.next_probe = p.next_probe.min(due);
        }
    }
    g.pulse_gen
}

#[allow(clippy::too_many_arguments)]
async fn probe_peer(
    key: String,
    target_id: String,
    address: Ipv6Addr,
    port: u16,
    scope: u32,
    stop_rx: watch::Receiver<bool>,
    events: Arc<Events>,
    tls: Arc<ClientConfig>,
    inner: Arc<Mutex<Inner>>,
) {
    let gens_of = |inner: &Arc<Mutex<Inner>>| {
        let g = inner.lock().unwrap_or_else(|e| e.into_inner());
        (g.addr_gen, g.pulse_gen)
    };
    let (mut addr_gen, pulse_gen) = gens_of(&inner);
    let mut res = sender::receiver_identity(address, port, scope, tls.clone()).await;
    if let Err(ProbeError::Unreachable { phase, detail, .. }) = &res {
        let warmup = matches!(*phase, "tls" | "http") && detail.starts_with(sender::DROPPED);
        let rotated =
            gens_of(&inner).0 != addr_gen || (*phase == "tcp" && is_rotation_error(detail));
        if !*stop_rx.borrow() && (warmup || rotated) {
            let wait = if rotated {
                ROTATION_RETRY
            } else {
                DISCOVER_WARMUP_RETRY
            };
            let mut stop = stop_rx.clone();
            let stopped = tokio::select! {
                _ = tokio::time::sleep(wait) => false,
                _ = stop.wait_for(|s| *s) => true,
            };
            let quiet = inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .uploading(Instant::now());
            if !stopped && !quiet {
                addr_gen = gens_of(&inner).0;
                res = sender::receiver_identity(address, port, scope, tls).await;
            }
        }
    }
    let mut pulsed = false;
    let (found, is_shy, should_repulse) = match res {
        Ok(Some(identity)) => (Some(identity), false, false),
        Ok(None) => (None, true, false),
        Err(ProbeError::Unwilling(e)) => {
            log::info!("a receiver at {address} refuses this computer: {e}");
            (None, true, false)
        }
        Err(ProbeError::Unreachable { kind, detail, .. }) => {
            log::info!("a receiver at {address} does not answer yet: {detail}");
            (None, false, kind == std::io::ErrorKind::ConnectionRefused)
        }
    };
    if should_repulse && !*stop_rx.borrow() {
        let beacon = {
            let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            let current = g.probe_is_current(addr_gen, &key, &target_id, address, port);
            if current && !g.uploading(now) {
                g.take_external_repulse(now)
            } else {
                None
            }
        };
        if beacon.is_some_and(|b| b.repulse()) {
            forget_failures(&inner);
            pulsed = true;
            log::info!("Bluetooth beacon re-pulsed (refused)");
        }
    }
    {
        let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
        let stopped = *stop_rx.borrow();
        let g_addr_gen = g.addr_gen;
        let pulse_advanced = g.pulse_gen != pulse_gen;
        if let Some(p) = g.peers.get_mut(&key).filter(|p| p.target_id == target_id) {
            p.probing = false;
            if g_addr_gen != addr_gen {
                p.shy = false;
                p.fail_count = 0;
                p.next_probe = Instant::now();
            } else {
                p.shy = is_shy;
                let effective_pulsed = pulsed || (found.is_none() && !is_shy && pulse_advanced);
                p.next_probe =
                    Instant::now() + probe_pause(p, found.is_some(), is_shy, effective_pulsed);
            }
            if let Some(identity) = found.filter(|_| g_addr_gen == addr_gen) {
                if !stopped && p.address == address && p.port == port {
                    g.publish(&key, identity, &events);
                }
            }
        }
    }
}

pub struct Sending {
    events: Arc<Events>,
    sender_name: Arc<Mutex<String>>,
    looking: Arc<tokio::sync::Mutex<Looking>>,
    tls: Arc<ClientConfig>,
    watches: Arc<Mutex<HashMap<String, Arc<SendWatch>>>>,
    slots: Arc<tokio::sync::Semaphore>,
    lanes: Mutex<HashMap<Vec<u8>, std::sync::Weak<tokio::sync::Semaphore>>>,
}

impl Sending {
    pub fn new(
        events: Arc<Events>,
        sender_name: String,
        looking: Arc<tokio::sync::Mutex<Looking>>,
        tls: Arc<ClientConfig>,
    ) -> Self {
        Sending {
            events,
            sender_name: Arc::new(Mutex::new(sender_name)),
            looking,
            tls,
            watches: Arc::new(Mutex::new(HashMap::new())),
            slots: Arc::new(tokio::sync::Semaphore::new(2)),
            lanes: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_sender_name(&self, name: String) {
        *self.sender_name.lock().unwrap_or_else(|e| e.into_inner()) = name;
    }

    pub async fn start(
        &self,
        key: String,
        peer_key: String,
        paths: Vec<String>,
        scope: Option<u32>,
        urls: Option<Vec<String>>,
        file_icon: Option<Vec<u8>>,
    ) {
        let fail = |reason: &str, detail: Option<&str>| {
            self.events.say(
                "send",
                serde_json::json!({"id": key, "state": "failed", "reason": reason, "detail": detail}),
            );
        };
        let Some(scope) = scope else {
            fail("gone", None);
            return;
        };
        let selected = {
            let l = self.looking.lock().await;
            let g = l.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.selected(&peer_key)
        };
        let Some(SelectedPeer {
            key: peer_key,
            endpoint: peer,
            certificate,
            route,
        }) = selected
        else {
            fail("gone", None);
            return;
        };
        let lane = {
            let mut lanes = self.lanes.lock().unwrap_or_else(|e| e.into_inner());
            lanes.retain(|_, v| v.strong_count() > 0);
            let weak = lanes.entry(certificate.as_ref().to_vec()).or_default();
            weak.upgrade().unwrap_or_else(|| {
                let lane = Arc::new(tokio::sync::Semaphore::new(1));
                *weak = Arc::downgrade(&lane);
                lane
            })
        };
        let upload_state = self.looking.lock().await.inner.clone();
        let pk_cb = peer_key.clone();
        let watch = SendWatch::new(
            self.events.clone(),
            key.clone(),
            0,
            certificate,
            Box::new(move || {
                let now = Instant::now();
                let mut g = upload_state.lock().unwrap_or_else(|e| e.into_inner());
                g.last_upload = Some(now);
                let until = now + Duration::from_secs(6);
                let held = g.hold_until.entry(pk_cb.clone()).or_insert(until);
                *held = (*held).max(until);
            }),
        );
        let _ = watch.route.set(route);
        {
            let mut jobs = self.watches.lock().unwrap_or_else(|e| e.into_inner());
            if jobs.contains_key(&key) {
                return;
            }
            if jobs.len() >= 32 {
                drop(jobs);
                fail("busy", Some("outgoing queue full"));
                return;
            }
            jobs.insert(key.clone(), watch.clone());
        }
        let slots = self.slots.clone();
        let looking = self.looking.clone();
        let sender_name = self
            .sender_name
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let tls = self.tls.clone();
        let watches = self.watches.clone();

        tokio::spawn(async move {
            let prepare = async {
                let local = lane.acquire_owned().await.expect("lane is never closed");
                let global = slots.acquire_owned().await.expect("scheduler is never closed");
                let memory = crate::control::memory()
                    .acquire_many(8)
                    .await
                    .expect("permanent buffer budget");
                watch.stage(crate::control::Phase::Preflight);
                let result = tokio::task::spawn_blocking(move || match urls {
                    Some(u) if !u.is_empty() => {
                        sender::outgoing_urls(&u).map(|v| (Some(v), Vec::new()))
                    }
                    _ => sender::outgoing(&paths).map(|f| (None, f)),
                })
                .await
                .unwrap_or_else(|e| Err(("unreadable", e.to_string())));
                result.map(|(urls, files)| (local, global, memory, urls, files))
            };
            let ready = tokio::select! {
                biased;
                _ = watch.abort.notified() => Err(("cancelled", String::new())),
                result = prepare => result,
            };
            let (_local, _global, _memory, valid_urls, files) = match ready {
                Ok(job) => job,
                Err((why, detail)) => {
                    if why == "cancelled" {
                        watch.state("cancelled", None, None, None);
                    } else {
                        watch.state("failed", None, Some(why), Some(&detail));
                    }
                    watches
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&key);
                    return;
                }
            };
            watch
                .total
                .store(sender::payload_bytes(&files), Ordering::Release);
            let current = {
                let l = looking.lock().await;
                let mut g = l.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.transfers.insert(key.clone(), Arc::downgrade(&watch));
                g.endpoint(&watch.receiver).unwrap_or(peer)
            };
            run_send(
                watch,
                peer_key,
                current,
                files,
                valid_urls,
                file_icon,
                scope,
                looking,
                sender_name,
                tls,
                watches,
            )
            .await;
        });
    }

    pub fn cancel(&self, key: &str) {
        if let Some(w) = self
            .watches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .cloned()
        {
            w.cancel();
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_send(
    watch: Arc<SendWatch>,
    peer_key: String,
    mut target: (Ipv6Addr, u16),
    files: Vec<OutgoingFile>,
    urls: Option<Vec<String>>,
    file_icon: Option<Vec<u8>>,
    scope: u32,
    looking: Arc<tokio::sync::Mutex<Looking>>,
    sender_name: String,
    tls: Arc<ClientConfig>,
    watches: Arc<Mutex<HashMap<String, Arc<SendWatch>>>>,
) {
    looking
        .lock()
        .await
        .keep_alive(&peer_key, Duration::from_secs(15));
    let mut sent_ok = false;
    let mut retry_deadline = Instant::now() + PRE_ASK_RETRY_WINDOW;
    let mut ask_drops = 0u32;
    let mut refused_retries = 0u32;
    let mut followed_once = false;
    let hard_deadline = Instant::now() + ROTATION_SEND_DEADLINE;
    let mut rotation_retries = 0u32;

    loop {
        let gen_before = looking.lock().await.addr_gen();
        let res = if let Some(u) = &urls {
            sender::deliver_urls(
                target.0,
                target.1,
                scope,
                tls.clone(),
                &sender_name,
                u,
                &watch,
            )
            .await
        } else {
            sender::deliver(
                target.0,
                target.1,
                scope,
                tls.clone(),
                &sender_name,
                &files,
                file_icon.as_deref(),
                &watch,
            )
            .await
        };

        let rotated = match &res {
            Err(DeliverError::Retryable { detail, .. }) => {
                is_rotation_error(detail) || looking.lock().await.addr_gen() != gen_before
            }
            Err(DeliverError::Timeout {
                was_accepted: false,
            }) => looking.lock().await.addr_gen() != gen_before,
            _ => false,
        };
        if rotated
            && !watch.was_accepted.load(Ordering::Acquire)
            && !watch.cancelled.load(Ordering::Acquire)
            && rotation_retries < 3
            && Instant::now() < hard_deadline
        {
            rotation_retries += 1;
            let pulsed = {
                let l = looking.lock().await;
                let pulsed = l.repulse_beacon("send_rotated");
                l.keep_alive(&peer_key, Duration::from_secs(15));
                pulsed
            };
            watch.connecting();
            wait_or_cancel(
                &watch,
                if pulsed {
                    REPULSE_PROBE_WAIT
                } else {
                    ROTATION_RETRY
                },
            )
            .await;
            if watch.cancelled.load(Ordering::Acquire) {
                watch.state("cancelled", None, None, None);
                break;
            }
            if let Some(fresh) = looking.lock().await.peer(&watch.receiver) {
                target = fresh;
            }
            continue;
        }

        match res {
            Ok(outcome) => {
                let done = (outcome == Outcome::Sent).then_some(watch.total());
                watch.state(outcome.as_str(), done, None, None);
                sent_ok = outcome == Outcome::Sent;
                break;
            }
            Err(DeliverError::UnconfirmedResponse(status)) => {
                watch.unconfirmed_response(status);
                break;
            }
            Err(DeliverError::Unconfirmed(detail)) => {
                watch.state("failed", Some(watch.total()), Some("unconfirmed"), Some(&detail));
                break;
            }
            Err(DeliverError::ReceiverChanged) => {
                looking
                    .lock()
                    .await
                    .invalidate_certificate(&peer_key, &watch.receiver);
                watch.state("failed", None, Some("receiver_changed"), None);
                break;
            }
            Err(DeliverError::Cancelled) => {
                watch.state("cancelled", None, None, None);
                break;
            }
            Err(DeliverError::Retryable {
                ask_drop,
                refused,
                reached,
                detail,
            }) => {
                if watch.cancelled.load(Ordering::Acquire) {
                    watch.state("cancelled", None, None, None);
                    break;
                }
                if ask_drop
                    && !watch.was_accepted.load(Ordering::Acquire)
                    && ask_drops < 3
                    && Instant::now() < retry_deadline
                {
                    ask_drops += 1;
                    let pulsed = {
                        let l = looking.lock().await;
                        let pulsed = l.repulse_beacon("send_refused");
                        l.keep_alive(&peer_key, Duration::from_secs(if pulsed { 10 } else { 6 }));
                        pulsed
                    };
                    let now = Instant::now();
                    retry_deadline =
                        extend_retry_deadline(retry_deadline, now, pulsed, hard_deadline);
                    let wait = pre_ask_retry_wait(pulsed);
                    watch.connecting();
                    wait_or_cancel(&watch, wait).await;
                    if watch.cancelled.load(Ordering::Acquire) {
                        watch.state("cancelled", None, None, None);
                        break;
                    }
                    if let Some(fresh) = looking.lock().await.peer(&watch.receiver) {
                        target = fresh;
                    }
                    continue;
                }
                if refused
                    && !reached
                    && refused_retries < PRE_ASK_MAX_REFUSED_RETRIES
                    && Instant::now() < retry_deadline
                {
                    refused_retries += 1;
                    let pulsed = {
                        let l = looking.lock().await;
                        let pulsed = l.repulse_beacon("send_refused");
                        l.keep_alive(&peer_key, Duration::from_secs(if pulsed { 10 } else { 6 }));
                        pulsed
                    };
                    let now = Instant::now();
                    retry_deadline =
                        extend_retry_deadline(retry_deadline, now, pulsed, hard_deadline);
                    let wait = pre_ask_retry_wait(pulsed);
                    wait_or_cancel(&watch, wait).await;
                    if watch.cancelled.load(Ordering::Acquire) {
                        watch.state("cancelled", None, None, None);
                        break;
                    }
                    if let Some(fresh) = looking.lock().await.peer(&watch.receiver) {
                        target = fresh;
                    }
                    continue;
                }
                if !ask_drop && !reached && !followed_once {
                    followed_once = true;
                    let failed_at = Instant::now();
                    let (inner, wanted) = {
                        let l = looking.lock().await;
                        (l.inner.clone(), l.wanted.clone())
                    };
                    let alternate = tokio::select! {
                        _ = watch.abort.notified() => {
                            watch.state("cancelled", None, None, None);
                            break;
                        }
                        r = wait_for_peer(&inner, &wanted, &watch.receiver, target, failed_at, FOLLOW_DURATION) => r,
                    };
                    if let Some(fresh) = alternate {
                        target = fresh;
                        retry_deadline =
                            (Instant::now() + PRE_ASK_RETRY_WINDOW).min(hard_deadline);
                        ask_drops = 0;
                        refused_retries = 0;
                        continue;
                    }
                }
                let reason = if reached { "broken" } else { "unreachable" };
                watch.state("failed", None, Some(reason), Some(&detail));
                break;
            }
            Err(DeliverError::Timeout { was_accepted }) => {
                if watch.cancelled.load(Ordering::Acquire) {
                    watch.state("cancelled", None, None, None);
                    break;
                }
                if !was_accepted && !watch.reached.load(Ordering::Acquire) && !followed_once {
                    followed_once = true;
                    let failed_at = Instant::now();
                    let (inner, wanted) = {
                        let l = looking.lock().await;
                        (l.inner.clone(), l.wanted.clone())
                    };
                    let alternate = tokio::select! {
                        _ = watch.abort.notified() => {
                            watch.state("cancelled", None, None, None);
                            break;
                        }
                        r = wait_for_peer(&inner, &wanted, &watch.receiver, target, failed_at, FOLLOW_DURATION) => r,
                    };
                    if let Some(fresh) = alternate {
                        target = fresh;
                        retry_deadline =
                            (Instant::now() + PRE_ASK_RETRY_WINDOW).min(hard_deadline);
                        ask_drops = 0;
                        refused_retries = 0;
                        continue;
                    }
                }
                let reason = if was_accepted {
                    "stalled"
                } else {
                    "no_answer"
                };
                watch.state("failed", None, Some(reason), None);
                break;
            }
            Err(DeliverError::Failed { reached, detail }) => {
                if watch.cancelled.load(Ordering::Acquire) {
                    watch.state("cancelled", None, None, None);
                } else {
                    let reason = if reached { "broken" } else { "unreachable" };
                    watch.state("failed", None, Some(reason), Some(&detail));
                }
                break;
            }
        }
    }

    finish_send(&watch.key, &peer_key, sent_ok, &looking, &watches).await;
}

async fn wait_or_cancel(watch: &SendWatch, delay: Duration) {
    tokio::select! {
        _ = tokio::time::sleep(delay) => (),
        _ = watch.abort.notified() => (),
    }
}

async fn wait_for_peer(
    inner: &Arc<Mutex<Inner>>,
    wanted: &Arc<AtomicBool>,
    certificate: &CertificateDer<'_>,
    failed: (Ipv6Addr, u16),
    since: Instant,
    wait: Duration,
) -> Option<(Ipv6Addr, u16)> {
    let deadline = Instant::now() + wait;
    loop {
        {
            let g = inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(endpoint) = g.fresh_endpoint(certificate, failed, since) {
                return Some(endpoint);
            }
        }
        if Instant::now() >= deadline || !wanted.load(Ordering::Acquire) {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

async fn finish_send(
    key: &str,
    peer_key: &str,
    sent_ok: bool,
    looking: &Arc<tokio::sync::Mutex<Looking>>,
    watches: &Arc<Mutex<HashMap<String, Arc<SendWatch>>>>,
) {
    {
        let l = looking.lock().await;
        l.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .transfers
            .remove(key);
        if sent_ok {
            l.keep_alive(peer_key, POST_SEND_HOLD);
        } else {
            l.release_hold(peer_key);
        }
    }
    watches
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(key);
}
