// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! AirDrop send + receive protocol engine.

pub mod beacon;
pub mod common;
mod control;
pub mod cpio;
pub mod dvzip;
pub mod engine;
pub mod events;
pub mod extract;
pub mod http;
pub mod identity;
pub mod looking;
pub mod mdns;
pub mod netif;
mod proof;
pub mod receiver;
pub mod sender;
pub mod tuning;
pub mod zip;

use engine::{Incoming, Settings, SettingsData};
use events::Events;
use looking::{DiscoveredPeer, Looking, Sending};
use receiver::{MediaMode, Receiving, DEFAULT_FLAGS, DEFAULT_MAX_RECEIVE_PERCENT, DEFAULT_MODEL, DEFAULT_PORT};
use sender::DEFAULT_INTERFACE;
use serde_json::{json, Value};
use std::net::Ipv6Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;

const LINK_POLL: Duration = Duration::from_secs(1);

fn default_host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.split('.').next().unwrap_or("nekodrop").trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "nekodrop".into())
}

pub fn default_receive_dir() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dl = base.join("Downloads").join("AirDrop");
    if std::fs::create_dir_all(&dl).is_ok() {
        dl
    } else {
        base.join("Downloads")
    }
}

fn find_link(alias: &str) -> Option<(u32, Ipv6Addr)> {
    let idx = netif::interface_index(alias)?;
    let addr = netif::link_local_address(idx)?;
    Some((idx, addr))
}

type Link = (u32, Ipv6Addr);
fn observed_link(current: Option<Link>, found: Option<Link>, missing: &mut bool) -> Option<Link> {
    let first_miss = found.is_none() && !*missing;
    *missing = found.is_none();
    if first_miss {
        current
    } else {
        found
    }
}

pub struct AirDropSender {
    events: Arc<Events>,
    looking: Arc<tokio::sync::Mutex<Looking>>,
    sending: Sending,
    receiving: Arc<tokio::sync::Mutex<Receiving>>,
    incoming: Arc<Incoming>,
    settings: Settings,
    receive_wanted: Arc<AtomicBool>,
    scope: Arc<Mutex<Option<(u32, Ipv6Addr)>>>,
    stop_tx: watch::Sender<bool>,
    link_task: Option<JoinHandle<()>>,
}

impl AirDropSender {
    pub fn start(
        sender_name: Option<String>,
        iface_alias: Option<&str>,
        emit_stdout: bool,
    ) -> Result<Self, identity::IdentityError> {
        Self::start_full(sender_name, iface_alias, None, true, emit_stdout)
    }

    pub fn start_full(
        sender_name: Option<String>,
        iface_alias: Option<&str>,
        receive_dir: Option<PathBuf>,
        ask: bool,
        emit_stdout: bool,
    ) -> Result<Self, identity::IdentityError> {
        let events = if emit_stdout {
            Events::stdout()
        } else {
            Events::channel()
        };
        let tls_client = identity::client_config()?;
        let name = sender_name.unwrap_or_else(default_host_name);
        let dest = receive_dir.clone().unwrap_or_else(default_receive_dir);
        let _ = std::fs::create_dir_all(&dest);
        let tls_server = identity::server_config(&identity::default_keys_dir())?;
        let settings = Arc::new(Mutex::new(SettingsData {
            name: name.clone(),
            model: DEFAULT_MODEL.into(),
            dest,
            ask,
            port: DEFAULT_PORT,
            flags: DEFAULT_FLAGS,
            max_receive_percent: DEFAULT_MAX_RECEIVE_PERCENT,
            interface_index: 0,
            preserve_timestamps: true,
            media_mode: MediaMode::Original,
        }));
        let incoming = Incoming::new(events.clone(), settings.clone());
        let receiving = Arc::new(tokio::sync::Mutex::new(Receiving::new(
            events.clone(),
            settings.clone(),
            incoming.clone(),
            tls_server,
            false,
        )));
        let receive_wanted = Arc::new(AtomicBool::new(receive_dir.is_some()));

        let looking = Arc::new(tokio::sync::Mutex::new(Looking::new(
            events.clone(),
            tls_client.clone(),
        )));
        let sending = Sending::new(events.clone(), name, looking.clone(), tls_client);
        let scope = Arc::new(Mutex::new(None::<(u32, Ipv6Addr)>));
        let (stop_tx, mut stop_rx) = watch::channel(false);

        let iface = iface_alias.unwrap_or(DEFAULT_INTERFACE).to_string();
        let events_bg = events.clone();
        let looking_bg = looking.clone();
        let receiving_bg = receiving.clone();
        let receive_wanted_bg = receive_wanted.clone();
        let scope_bg = scope.clone();

        let link_task = tokio::spawn(async move {
            let subscription = netif::subscribe();
            let mut current: Option<(u32, Ipv6Addr)> = None;
            let mut missing = false;
            loop {
                if *stop_rx.borrow() {
                    break;
                }
                let found = observed_link(current, find_link(&iface), &mut missing);
                if let (Some((idx, addr)), Some((cur_idx, _))) = (found, current) {
                    if idx == cur_idx && found != current {
                        looking_bg.lock().await.local_address_changed(addr);
                        if !receiving_bg.lock().await.update_address(idx, addr)
                            && receive_wanted_bg.load(Ordering::Acquire)
                        {
                            let mut r = receiving_bg.lock().await;
                            r.stop(None).await;
                            r.start(idx, addr);
                        }
                        current = found;
                    }
                }
                if found != current {
                    let new_scope = found.map(|(idx, _)| idx);
                    *scope_bg.lock().unwrap_or_else(|e| e.into_inner()) = found;
                    looking_bg.lock().await.link(new_scope).await;
                    {
                        let mut r = receiving_bg.lock().await;
                        r.stop(None).await;
                        if let Some((idx, addr)) = found.filter(|_| receive_wanted_bg.load(Ordering::Acquire)) {
                            r.start(idx, addr);
                        }
                    }
                    current = found;
                    events_bg.say("link", json!({"up": found.is_some()}));
                }
                let poll = if subscription.is_some() && current.is_some() && !missing {
                    Duration::from_secs(3)
                } else {
                    LINK_POLL
                };
                tokio::select! {
                    _ = tokio::time::sleep(poll) => {}
                    _ = netif::changed(), if subscription.is_some() => {
                        tokio::time::sleep(Duration::from_millis(75)).await;
                    }
                    _ = stop_rx.changed() => break,
                }
            }
        });

        Ok(Self {
            events,
            looking,
            sending,
            receiving,
            incoming,
            settings,
            receive_wanted,
            scope,
            stop_tx,
            link_task: Some(link_task),
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Value> {
        self.events.subscribe()
    }

    pub async fn set_looking(&self, on: bool) {
        self.looking.lock().await.look(on).await;
    }

    pub async fn set_receiving(&self, on: bool) {
        self.receive_wanted.store(on, Ordering::Release);
        let cur = *self.scope.lock().unwrap_or_else(|e| e.into_inner());
        let mut r = self.receiving.lock().await;
        if on {
            if let Some((idx, addr)) = cur {
                r.start(idx, addr);
            }
        } else {
            r.stop(Some("disabled")).await;
        }
    }

    pub fn answer_incoming(&self, key: &str, accept: bool) -> bool {
        self.incoming.answer(key, accept)
    }

    pub fn cancel_incoming(&self, key: &str) -> bool {
        self.incoming.cancel(key)
    }

    pub fn set_receive_dir(&self, dir: PathBuf) {
        let _ = std::fs::create_dir_all(&dir);
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).dest = dir;
    }

    pub fn set_receive_ask(&self, ask: bool) {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).ask = ask;
    }

    pub async fn peers(&self) -> Vec<DiscoveredPeer> {
        self.looking.lock().await.peers()
    }

    pub fn link_up(&self) -> bool {
        self.scope.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    pub async fn send_files(&self, transfer_id: String, peer: String, files: Vec<String>) {
        let scope = self.scope.lock().unwrap_or_else(|e| e.into_inner()).map(|(idx, _)| idx);
        self.sending
            .start(transfer_id, peer, files, scope, None, None)
            .await;
    }

    pub async fn send_urls(&self, transfer_id: String, peer: String, urls: Vec<String>) {
        let scope = self.scope.lock().unwrap_or_else(|e| e.into_inner()).map(|(idx, _)| idx);
        self.sending
            .start(transfer_id, peer, Vec::new(), scope, Some(urls), None)
            .await;
    }

    pub fn cancel(&self, transfer_id: &str) {
        self.sending.cancel(transfer_id);
    }

    pub async fn shutdown(mut self) {
        let _ = self.stop_tx.send(true);
        self.receiving.lock().await.stop(Some("shutdown")).await;
        self.looking.lock().await.look(false).await;
        if let Some(t) = self.link_task.take() {
            let _ = tokio::time::timeout(Duration::from_secs(2), t).await;
        }
        self.events.drain().await;
    }
}
