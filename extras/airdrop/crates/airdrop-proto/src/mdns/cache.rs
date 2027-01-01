// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Per-interface mDNS cache for AirDrop peer discovery.

use super::{response_records, Value, TYPE_AAAA, TYPE_PTR, TYPE_SRV, TYPE_TXT};
use std::collections::HashMap;
use std::net::Ipv6Addr;
use std::time::{Duration, Instant};

const CACHE_LIMIT: usize = 512;
const MAX_LIFE: u32 = 4500;
const QUERY_BYTES: usize = 1200;

pub(super) fn flags(mut data: &[u8]) -> Option<u32> {
    let mut result = None;
    while let Some((&len, rest)) = data.split_first() {
        let (pair, next) = rest.split_at_checked(len as usize)?;
        if let Some(value) = pair.strip_prefix(b"flags=") {
            if result.is_none() {
                result = std::str::from_utf8(value).ok()?.parse().ok();
            }
        }
        data = next;
    }
    result
}

struct Timed<T> {
    value: T,
    heard: Instant,
    until: Instant,
}

impl<T> Timed<T> {
    fn new(value: T, now: Instant, ttl: u32) -> Self {
        Self {
            value,
            heard: now,
            until: now + Duration::from_secs(ttl.min(MAX_LIFE) as u64),
        }
    }
}

fn insert<T>(map: &mut HashMap<String, Timed<T>>, key: String, record: Timed<T>) {
    if map.len() < CACHE_LIMIT || map.contains_key(&key) {
        map.insert(key, record);
    }
}

struct Service {
    host: String,
    port: u16,
    source: Ipv6Addr,
    needs_address: bool,
}

pub struct Instances {
    type_name: String,
    suffix: String,
    names: HashMap<String, Timed<Ipv6Addr>>,
    services: HashMap<String, Timed<Service>>,
    addresses: HashMap<String, Timed<Ipv6Addr>>,
    capabilities: HashMap<String, Timed<(Ipv6Addr, u32)>>,
    last_packet: Option<(Ipv6Addr, Instant, Vec<u8>)>,
}

impl Instances {
    pub fn new(service_type: &str) -> Self {
        let type_name = service_type.to_lowercase();
        Self {
            suffix: format!(".{type_name}"),
            type_name,
            names: HashMap::new(),
            services: HashMap::new(),
            addresses: HashMap::new(),
            capabilities: HashMap::new(),
            last_packet: None,
        }
    }

    pub fn feed(&mut self, p: &[u8], source: Ipv6Addr) -> bool {
        self.feed_at(p, source, Instant::now())
    }

    fn expire(&mut self, now: Instant) {
        self.names.retain(|_, v| v.until > now);
        self.services.retain(|_, v| v.until > now);
        self.addresses.retain(|_, v| v.until > now);
        self.capabilities.retain(|_, v| v.until > now);
    }

    fn feed_at(&mut self, p: &[u8], source: Ipv6Addr, now: Instant) -> bool {
        if let Some((last, when, packet)) = &self.last_packet {
            if *last == source
                && now.saturating_duration_since(*when) < Duration::from_millis(25)
                && packet == p
            {
                return false;
            }
        }
        let records = response_records(p);
        if records.is_empty() {
            return false;
        }
        self.expire(now);
        let mut buf = self.last_packet.take().map(|(_, _, b)| b).unwrap_or_default();
        buf.clear();
        buf.extend_from_slice(p);
        self.last_packet = Some((source, now, buf));
        let mut relevant = false;
        for (name, _, ttl, value) in records {
            match value {
                Value::Ptr(instance)
                    if name == self.type_name && instance.ends_with(&self.suffix) =>
                {
                    if ttl > 0 {
                        insert(&mut self.names, instance, Timed::new(source, now, ttl));
                    } else if self.names.get(&instance).is_some_and(|v| v.value == source) {
                        self.names.remove(&instance);
                    }
                }
                Value::Srv(host, port) if name.ends_with(&self.suffix) => {
                    if ttl == 0 || port == 0 {
                        if self.services.get(&name).is_some_and(|v| {
                            v.value.host == host && v.value.port == port && v.value.source == source
                        }) {
                            self.services.remove(&name);
                        }
                    } else {
                        if self
                            .services
                            .get(&name)
                            .is_some_and(|old| old.value.source != source)
                            && self
                                .addresses
                                .get(&host)
                                .is_some_and(|a| a.value != source && a.heard < now)
                        {
                            self.addresses.remove(&host);
                        }
                        let needs_address = self.addresses.contains_key(&host);
                        let service = Service {
                            host,
                            port,
                            source,
                            needs_address,
                        };
                        insert(&mut self.services, name, Timed::new(service, now, ttl));
                    }
                }
                Value::Flags(bits) if name.ends_with(&self.suffix) => {
                    if ttl > 0 {
                        insert(
                            &mut self.capabilities,
                            name,
                            Timed::new((source, bits), now, ttl),
                        );
                    } else if self
                        .capabilities
                        .get(&name)
                        .is_some_and(|v| v.value == (source, bits))
                    {
                        self.capabilities.remove(&name);
                    }
                }
                Value::Aaaa(addr) if addr.is_unicast_link_local() => {
                    if ttl > 0 {
                        for srv in self.services.values_mut().filter(|s| s.value.host == name) {
                            srv.value.needs_address = true;
                        }
                        insert(&mut self.addresses, name, Timed::new(addr, now, ttl));
                    } else if self.addresses.get(&name).is_some_and(|v| v.value == addr) {
                        self.addresses.remove(&name);
                    }
                }
                _ => continue,
            }
            relevant = true;
        }
        relevant
    }

    pub fn drop_address(&mut self, target: Ipv6Addr) {
        self.last_packet = None;
        self.services.retain(|name, service| {
            let keep = service.value.source != target
                && !self
                    .addresses
                    .get(&service.value.host)
                    .is_some_and(|a| a.value == target);
            if !keep {
                self.names.remove(name);
                self.capabilities.remove(name);
            }
            keep
        });
        self.addresses.retain(|_, a| a.value != target);
    }

    pub(super) fn questions_at(&self, now: Instant, turn: usize) -> Vec<(String, u16)> {
        let mut missing = Vec::new();
        for (instance, ptr) in &self.names {
            if ptr.until <= now {
                continue;
            }
            match self.services.get(instance).filter(|s| s.until > now) {
                None => missing.push((instance.clone(), TYPE_SRV)),
                Some(srv) => {
                    if !self
                        .addresses
                        .get(&srv.value.host)
                        .is_some_and(|a| a.until > now)
                    {
                        missing.push((srv.value.host.clone(), TYPE_AAAA));
                    }
                }
            }
            if turn % 4 == 0
                && !self
                    .capabilities
                    .get(instance)
                    .is_some_and(|v| v.until > now)
            {
                missing.push((instance.clone(), TYPE_TXT));
            }
        }
        missing.sort_unstable();
        missing.dedup();
        if !missing.is_empty() {
            let offset = turn % missing.len();
            missing.rotate_left(offset);
        }
        let mut bytes = 12 + self.type_name.len() + 6;
        let mut result = vec![(self.type_name.clone(), TYPE_PTR)];
        for (name, kind) in missing {
            if bytes + name.len() + 6 <= QUERY_BYTES {
                bytes += name.len() + 6;
                result.push((name, kind));
            }
        }
        result
    }

    pub(crate) fn recent_devices(&self, within: Duration) -> HashMap<Ipv6Addr, (Instant, u16)> {
        self.devices_at(Instant::now(), within)
    }

    fn devices_at(&self, now: Instant, within: Duration) -> HashMap<Ipv6Addr, (Instant, u16)> {
        let mut latest = HashMap::new();
        for (name, ptr) in &self.names {
            if ptr.until <= now || now.saturating_duration_since(ptr.heard) > within {
                continue;
            }
            let Some(srv) = self.services.get(name).filter(|s| s.until > now) else {
                continue;
            };
            let service = &srv.value;
            let address = match self.addresses.get(&service.host).filter(|v| v.until > now) {
                Some(a) => a.value,
                None if !service.needs_address && service.source.is_unicast_link_local() => {
                    service.source
                }
                _ => continue,
            };
            let heard = ptr.heard;
            if latest.get(&address).is_none_or(|&(h, _)| h < heard) {
                latest.insert(address, (heard, service.port));
            }
        }
        latest
    }
}
