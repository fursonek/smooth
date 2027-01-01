// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Multi-adapter on-demand driver and AWDL radio orchestrator.

pub mod card;
pub mod catalog;
pub mod network;
pub mod recovery;
pub mod runtime;
pub mod session;

use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
pub struct HardwareStatus {
    pub elevated: bool,
    pub wired_ethernet_up: bool,
    pub current_wifi_profile: Option<String>,
    pub country: String,
    pub preferred_channel: i32,
    pub card_found: bool,
    pub card_family: Option<String>,
    pub card_instance_id: Option<String>,
    pub card_service: Option<String>,
    pub card_inf: Option<String>,
    pub card_bound_to_proxy: bool,
    pub concurrent_wifi_supported: bool,
    pub network_impact_note: String,
    pub runtime_ready: bool,
    pub runtime_error: Option<String>,
}

pub fn inspect_status(runtime_dir: Option<&Path>) -> HardwareStatus {
    let elevated = card::is_elevated();
    let wired_ethernet_up = network::wired_ethernet_up();
    let current_wifi_profile = network::current_wifi_profile();
    let country = network::system_country_code();
    let preferred_channel = network::preferred_awdl_channel(&country);
    let card = card::find_card(None);
    let runtime = runtime::RuntimeAssets::discover(runtime_dir);
    let concurrent_wifi = card.as_ref().is_some_and(|c| c.spec.concurrent_wifi);

    let (runtime_ready, runtime_error) = match (&runtime, &card) {
        (Ok(assets), Some(c)) => {
            if assets.radio_exe(c.spec.radio_exe).is_some() {
                (true, None)
            } else {
                (
                    false,
                    Some(format!(
                        "missing radio backend binary radio/{} for {}",
                        c.spec.radio_exe, c.family_name
                    )),
                )
            }
        }
        (Ok(_), None) => (true, None),
        (Err(e), _) => (false, Some(e.clone())),
    };

    let card_name = card
        .as_ref()
        .map(|c| c.family_name.as_str())
        .unwrap_or("无线网卡");
    let network_impact_note = if wired_ethernet_up {
        format!(
            "有线以太网在线：使用 AirDrop 时按需调度 {card_name}，不会影响有线网速与稳定性"
        )
    } else if concurrent_wifi {
        format!(
            "当前仅使用 Wi-Fi：{card_name} 支持并发模式，但建议优先连接有线网以获得最稳体验"
        )
    } else {
        format!(
            "当前仅使用 Wi-Fi：{card_name} 传输期间会按需临时接管无线网卡，结束后自动归还重连"
        )
    };

    HardwareStatus {
        elevated,
        wired_ethernet_up,
        current_wifi_profile,
        country,
        preferred_channel,
        card_found: card.is_some(),
        card_family: card.as_ref().map(|c| c.family_name.clone()),
        card_instance_id: card.as_ref().map(|c| c.instance_id.clone()),
        card_service: card.as_ref().map(|c| c.service.clone()),
        card_inf: card.as_ref().map(|c| c.inf_path.clone()),
        card_bound_to_proxy: card.as_ref().is_some_and(card::CardInfo::bound_to_proxy),
        concurrent_wifi_supported: concurrent_wifi,
        network_impact_note,
        runtime_ready,
        runtime_error,
    }
}
