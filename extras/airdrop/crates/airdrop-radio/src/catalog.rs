// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Multi-adapter Wi-Fi hardware catalog and backend launch planner.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioBus {
    Pci,
    Usb,
}

impl fmt::Display for RadioBus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pci => f.write_str("PCI"),
            Self::Usb => f.write_str("USB"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyKind {
    RegProxy,
    WinUsb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopMode {
    /// Exit automatically when `awdld.exe` closes its pipe (`nekodrop-radio-rtl.exe`).
    PipeClose,
    /// Graceful `quit\n` on stdin (`nekodrop-radio.exe`, `-mt`, `-mtk`, `-qca`, `-iwm`, `-rtw89`, `-aic`).
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdapterSpec {
    pub family: &'static str,
    pub bus: RadioBus,
    pub proxy: ProxyKind,
    pub radio_exe: &'static str,
    pub stop_mode: StopMode,
    pub concurrent_wifi: bool,
    pub vendor_patterns: &'static [&'static str],
    pub usb_flag_id: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioLaunch {
    pub radio_exe: &'static str,
    pub args: Vec<String>,
    pub stop_mode: StopMode,
    pub channel: i32,
    pub width: u32,
    pub awdld_he80: Option<bool>,
    pub awdl_single_stream: bool,
    pub awdl_no_ldpc: bool,
}

fn has_any_subsys(upper_instance_id: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|p| upper_instance_id.contains(p))
}

fn intel_social_be201(dev: &str, upper_id: &str) -> bool {
    const ARL_BE201: &[&str] = &[
        "SUBSYS_00E08086",
        "SUBSYS_00E48086",
        "SUBSYS_00E88086",
        "SUBSYS_00EC8086",
    ];
    const LNL_AX211: &[&str] = &[
        "SUBSYS_00908086",
        "SUBSYS_00948086",
        "SUBSYS_00988086",
        "SUBSYS_009C8086",
    ];
    (dev == "7740" && has_any_subsys(upper_id, ARL_BE201))
        || (dev == "A840" && !has_any_subsys(upper_id, LNL_AX211))
}

fn intel_limited_aggregate(dev: &str, upper_id: &str) -> bool {
    (dev == "E440" && upper_id.contains("SUBSYS_00948086")) || dev == "A840"
}

fn social_channel_44_149(preferred_ch: i32) -> i32 {
    if preferred_ch == 6 || preferred_ch == 44 {
        44
    } else {
        149
    }
}

/// Matches a Windows PnP PCI or USB adapter to its Smooth AirDrop radio backend profile.
pub fn match_adapter(
    bus: RadioBus,
    ven: &str,
    dev: &str,
    instance_id: &str,
) -> Option<AdapterSpec> {
    let ven = ven.to_ascii_uppercase();
    let dev = dev.to_ascii_uppercase();
    let upper_id = instance_id.to_ascii_uppercase();

    match bus {
        RadioBus::Pci => match (ven.as_str(), dev.as_str()) {
            // Realtek PCIe
            ("10EC", "C852") => Some(AdapterSpec {
                family: "Realtek RTL8852CE",
                bus,
                proxy: ProxyKind::RegProxy,
                radio_exe: "nekodrop-radio-rtl.exe",
                stop_mode: StopMode::PipeClose,
                concurrent_wifi: false,
                vendor_patterns: &["realtek"],
                usb_flag_id: None,
            }),
            ("10EC", "B852" | "B85B") => Some(AdapterSpec {
                family: "Realtek RTL8852BE",
                bus,
                proxy: ProxyKind::RegProxy,
                radio_exe: "nekodrop-radio-rtl.exe",
                stop_mode: StopMode::PipeClose,
                concurrent_wifi: false,
                vendor_patterns: &["realtek"],
                usb_flag_id: None,
            }),
            ("10EC", "C822") => Some(AdapterSpec {
                family: "Realtek RTL8822CE",
                bus,
                proxy: ProxyKind::RegProxy,
                radio_exe: "nekodrop-radio-rtl.exe",
                stop_mode: StopMode::PipeClose,
                concurrent_wifi: false,
                vendor_patterns: &["realtek"],
                usb_flag_id: None,
            }),
            ("10EC", "C821") => Some(AdapterSpec {
                family: "Realtek RTL8821CE",
                bus,
                proxy: ProxyKind::RegProxy,
                radio_exe: "nekodrop-radio-rtl.exe",
                stop_mode: StopMode::PipeClose,
                concurrent_wifi: false,
                vendor_patterns: &["realtek"],
                usb_flag_id: None,
            }),
            ("10EC", "8922" | "892B") => Some(AdapterSpec {
                family: "Realtek RTL8922AE",
                bus,
                proxy: ProxyKind::RegProxy,
                radio_exe: "nekodrop-radio-rtw89.exe",
                stop_mode: StopMode::Quit,
                concurrent_wifi: false,
                vendor_patterns: &["realtek"],
                usb_flag_id: None,
            }),

            // Intel PCIe
            ("8086", "43F0" | "A0F0" | "02F0" | "06F0" | "34F0" | "3DF0" | "4DF0") => {
                Some(AdapterSpec {
                    family: "Intel Wi-Fi 6 (Qu/QuZ)",
                    bus,
                    proxy: ProxyKind::RegProxy,
                    radio_exe: "nekodrop-radio.exe",
                    stop_mode: StopMode::Quit,
                    concurrent_wifi: true,
                    vendor_patterns: &["intel", "killer", "rivet networks"],
                    usb_flag_id: None,
                })
            }
            ("8086", "2723") => Some(AdapterSpec {
                family: "Intel Wi-Fi 6 AX200",
                bus,
                proxy: ProxyKind::RegProxy,
                radio_exe: "nekodrop-radio.exe",
                stop_mode: StopMode::Quit,
                concurrent_wifi: true,
                vendor_patterns: &["intel", "killer", "rivet networks"],
                usb_flag_id: None,
            }),
            ("8086", "2725") => Some(AdapterSpec {
                family: "Intel Wi-Fi 6E AX210/AX211",
                bus,
                proxy: ProxyKind::RegProxy,
                radio_exe: "nekodrop-radio.exe",
                stop_mode: StopMode::Quit,
                concurrent_wifi: true,
                vendor_patterns: &["intel", "killer", "rivet networks"],
                usb_flag_id: None,
            }),
            ("8086", "7A70" | "7AF0" | "51F0" | "51F1" | "54F0" | "7F70") => {
                let is_sof_hr =
                    (dev == "7AF0" || dev == "7A70") && upper_id.contains("SUBSYS_00748086");
                Some(AdapterSpec {
                    family: if is_sof_hr {
                        "Intel Wi-Fi 6 AX201 (SoF/HR)"
                    } else {
                        "Intel Wi-Fi 6E AX211 (So)"
                    },
                    bus,
                    proxy: ProxyKind::RegProxy,
                    radio_exe: "nekodrop-radio.exe",
                    stop_mode: StopMode::Quit,
                    concurrent_wifi: true,
                    vendor_patterns: &["intel", "killer", "rivet networks"],
                    usb_flag_id: None,
                })
            }
            ("8086", "272B") => Some(AdapterSpec {
                family: "Intel Wi-Fi 7 BE200",
                bus,
                proxy: ProxyKind::RegProxy,
                radio_exe: "nekodrop-radio.exe",
                stop_mode: StopMode::Quit,
                concurrent_wifi: true,
                vendor_patterns: &["intel", "killer", "rivet networks"],
                usb_flag_id: None,
            }),
            ("8086", "7740" | "A840" | "7E40" | "E440") => Some(AdapterSpec {
                family: if intel_social_be201(&dev, &upper_id) {
                    "Intel Wi-Fi 7 BE201"
                } else {
                    "Intel Wi-Fi 6E AX211"
                },
                bus,
                proxy: ProxyKind::RegProxy,
                radio_exe: "nekodrop-radio.exe",
                stop_mode: StopMode::Quit,
                concurrent_wifi: true,
                vendor_patterns: &["intel", "killer", "rivet networks"],
                usb_flag_id: None,
            }),
            ("8086", "A370" | "2526" | "24FD") => Some(AdapterSpec {
                family: "Intel Wireless-AC 9xxx/8265",
                bus,
                proxy: ProxyKind::RegProxy,
                radio_exe: "nekodrop-radio-iwm.exe",
                stop_mode: StopMode::Quit,
                concurrent_wifi: false,
                vendor_patterns: &["intel", "killer", "rivet networks"],
                usb_flag_id: None,
            }),

            // MediaTek / AMD RZ PCIe
            ("14C3", "7902") => Some(AdapterSpec {
                family: "MediaTek MT7902",
                bus,
                proxy: ProxyKind::RegProxy,
                radio_exe: "nekodrop-radio-mt.exe",
                stop_mode: StopMode::Quit,
                concurrent_wifi: false,
                vendor_patterns: &["mediatek", "amd"],
                usb_flag_id: None,
            }),
            ("14C3", "7925" | "0717") => Some(AdapterSpec {
                family: "MediaTek MT7925 / RZ717",
                bus,
                proxy: ProxyKind::RegProxy,
                radio_exe: "nekodrop-radio-mt.exe",
                stop_mode: StopMode::Quit,
                concurrent_wifi: false,
                vendor_patterns: &["mediatek", "amd"],
                usb_flag_id: None,
            }),
            ("14C3", "7927" | "6639" | "0738") => Some(AdapterSpec {
                family: "MediaTek MT7927 / RZ738",
                bus,
                proxy: ProxyKind::RegProxy,
                radio_exe: "nekodrop-radio-mt.exe",
                stop_mode: StopMode::Quit,
                concurrent_wifi: false,
                vendor_patterns: &["mediatek", "amd"],
                usb_flag_id: None,
            }),
            ("14C3", "7920" | "7961" | "0608" | "7922" | "0616") | ("0B48", "7922") => {
                Some(AdapterSpec {
                    family: "MediaTek MT7921 / MT7922",
                    bus,
                    proxy: ProxyKind::RegProxy,
                    radio_exe: "nekodrop-radio-mtk.exe",
                    stop_mode: StopMode::Quit,
                    concurrent_wifi: false,
                    vendor_patterns: &["mediatek", "amd"],
                    usb_flag_id: None,
                })
            }

            // Qualcomm PCIe (verified subsystems for WCN7850)
            ("17CB", "1107")
                if has_any_subsys(
                    &upper_id,
                    &["SUBSYS_E0F7105B", "SUBSYS_80001EAC", "SUBSYS_E0E617AA"],
                ) =>
            {
                Some(AdapterSpec {
                    family: "Qualcomm WCN7850",
                    bus,
                    proxy: ProxyKind::RegProxy,
                    radio_exe: "nekodrop-radio-qca.exe",
                    stop_mode: StopMode::Quit,
                    concurrent_wifi: false,
                    vendor_patterns: &["qualcomm"],
                    usb_flag_id: None,
                })
            }

            _ => None,
        },
        RadioBus::Usb => match (ven.as_str(), dev.as_str()) {
            ("0DB0", "991D") => Some(AdapterSpec {
                family: "Realtek USB (MSI 0DB0:991D)",
                bus,
                proxy: ProxyKind::WinUsb,
                radio_exe: "nekodrop-radio-rtl.exe",
                stop_mode: StopMode::PipeClose,
                concurrent_wifi: false,
                vendor_patterns: &["realtek", "msi", "tp-link"],
                usb_flag_id: Some("0db0:991d"),
            }),
            ("2357", "0150") => Some(AdapterSpec {
                family: "Realtek USB (TP-Link 2357:0150)",
                bus,
                proxy: ProxyKind::WinUsb,
                radio_exe: "nekodrop-radio-rtl.exe",
                stop_mode: StopMode::PipeClose,
                concurrent_wifi: false,
                vendor_patterns: &["realtek", "tp-link"],
                usb_flag_id: Some("2357:0150"),
            }),
            ("0BDA", "C820") => Some(AdapterSpec {
                family: "Realtek RTL8822CU USB",
                bus,
                proxy: ProxyKind::WinUsb,
                radio_exe: "nekodrop-radio-rtl.exe",
                stop_mode: StopMode::PipeClose,
                concurrent_wifi: false,
                vendor_patterns: &["realtek", "tp-link"],
                usb_flag_id: Some("0bda:c820"),
            }),
            ("0BDA", "C811") => Some(AdapterSpec {
                family: "Realtek RTL8821CU USB",
                bus,
                proxy: ProxyKind::WinUsb,
                radio_exe: "nekodrop-radio-rtl.exe",
                stop_mode: StopMode::PipeClose,
                concurrent_wifi: false,
                vendor_patterns: &["realtek"],
                usb_flag_id: Some("0bda:c811"),
            }),
            ("0BDA", "B851") => Some(AdapterSpec {
                family: "Realtek RTL8851BU USB",
                bus,
                proxy: ProxyKind::WinUsb,
                radio_exe: "nekodrop-radio-rtl.exe",
                stop_mode: StopMode::PipeClose,
                concurrent_wifi: false,
                vendor_patterns: &["realtek"],
                usb_flag_id: Some("0bda:b851"),
            }),
            ("A69C", "88DE") => Some(AdapterSpec {
                family: "AIC8800DC USB",
                bus,
                proxy: ProxyKind::WinUsb,
                radio_exe: "nekodrop-radio-aic.exe",
                stop_mode: StopMode::Quit,
                concurrent_wifi: false,
                vendor_patterns: &["aic", "ugreen", "aicssemi"],
                usb_flag_id: None,
            }),
            _ => None,
        },
    }
}

impl AdapterSpec {
    /// Plans the exact radio subprocess arguments and `awdld` capability overrides for this card.
    pub fn plan_launch(
        &self,
        ven: &str,
        dev: &str,
        instance_id: &str,
        preferred_channel: i32,
        country: &str,
    ) -> RadioLaunch {
        let ven = ven.to_ascii_uppercase();
        let dev = dev.to_ascii_uppercase();
        let upper_id = instance_id.to_ascii_uppercase();
        let cc = if country.trim().is_empty() {
            "US"
        } else {
            country.trim()
        };

        if self.radio_exe == "nekodrop-radio-aic.exe" {
            return RadioLaunch {
                radio_exe: self.radio_exe,
                args: vec![
                    "6".into(),
                    "--width".into(),
                    "20".into(),
                    "--instance".into(),
                    instance_id.to_string(),
                ],
                stop_mode: self.stop_mode,
                channel: 6,
                width: 20,
                awdld_he80: Some(false),
                awdl_single_stream: true,
                awdl_no_ldpc: false,
            };
        }

        if let Some(usb_id) = self.usb_flag_id {
            let is_c811 = usb_id == "0bda:c811";
            let is_b851 = usb_id == "0bda:b851";
            let width = if is_c811 {
                if preferred_channel > 14 {
                    40
                } else {
                    20
                }
            } else {
                80
            };
            let mut args = vec![
                preferred_channel.to_string(),
                "--width".into(),
                width.to_string(),
                "--usb".into(),
                usb_id.into(),
            ];
            if is_c811 {
                args.extend([
                    "--retries".into(),
                    "62".into(),
                    "--data-rate".into(),
                    "VHT1SS_MCS9/40/SGI".into(),
                ]);
            } else if is_b851 {
                args.extend(["--retries".into(), "62".into()]);
            }
            return RadioLaunch {
                radio_exe: self.radio_exe,
                args,
                stop_mode: self.stop_mode,
                channel: preferred_channel,
                width,
                awdld_he80: if is_c811 { Some(false) } else { None },
                awdl_single_stream: false,
                awdl_no_ldpc: false,
            };
        }

        match (ven.as_str(), dev.as_str()) {
            ("10EC", "C821") => {
                let width = if preferred_channel > 14 { 40 } else { 20 };
                RadioLaunch {
                    radio_exe: self.radio_exe,
                    args: vec![
                        preferred_channel.to_string(),
                        "--width".into(),
                        width.to_string(),
                    ],
                    stop_mode: self.stop_mode,
                    channel: preferred_channel,
                    width,
                    awdld_he80: Some(false),
                    awdl_single_stream: false,
                    awdl_no_ldpc: true,
                }
            }
            ("10EC", "8922" | "892B") => RadioLaunch {
                radio_exe: self.radio_exe,
                args: vec![
                    preferred_channel.to_string(),
                    "--width".into(),
                    "80".into(),
                    "--country".into(),
                    cc.into(),
                ],
                stop_mode: self.stop_mode,
                channel: preferred_channel,
                width: 80,
                awdld_he80: None,
                awdl_single_stream: false,
                awdl_no_ldpc: false,
            },
            ("10EC", _) => RadioLaunch {
                radio_exe: self.radio_exe,
                args: vec![
                    preferred_channel.to_string(),
                    "--width".into(),
                    "80".into(),
                ],
                stop_mode: self.stop_mode,
                channel: preferred_channel,
                width: 80,
                awdld_he80: None,
                awdl_single_stream: false,
                awdl_no_ldpc: false,
            },

            ("8086", "A370" | "2526" | "24FD") => RadioLaunch {
                radio_exe: self.radio_exe,
                args: vec![
                    preferred_channel.to_string(),
                    "--width".into(),
                    "80".into(),
                    "--country".into(),
                    cc.into(),
                ],
                stop_mode: self.stop_mode,
                channel: preferred_channel,
                width: 80,
                awdld_he80: Some(false),
                awdl_single_stream: false,
                awdl_no_ldpc: false,
            },
            ("8086", "272B") => RadioLaunch {
                radio_exe: self.radio_exe,
                args: vec![
                    preferred_channel.to_string(),
                    "--width".into(),
                    "80".into(),
                    "--country".into(),
                    cc.into(),
                    "--tx-window".into(),
                    "64".into(),
                    "--aggregate".into(),
                    "--fast-unlock".into(),
                    "--coex-plan".into(),
                    "--bz-block-ack".into(),
                ],
                stop_mode: self.stop_mode,
                channel: preferred_channel,
                width: 80,
                awdld_he80: Some(false),
                awdl_single_stream: false,
                awdl_no_ldpc: false,
            },
            ("8086", "7740" | "A840" | "7E40" | "E440") => {
                let mut args = vec![
                    preferred_channel.to_string(),
                    "--width".into(),
                    "80".into(),
                    "--country".into(),
                    cc.into(),
                ];
                let awdld_he80 = if intel_social_be201(&dev, &upper_id) {
                    args.extend([
                        "--aggregate".into(),
                        "--he80".into(),
                        "--bz-block-ack".into(),
                    ]);
                    Some(false)
                } else if intel_limited_aggregate(&dev, &upper_id) {
                    args.push("--aggregate".into());
                    Some(false)
                } else {
                    args.extend([
                        "--tx-window".into(),
                        "64".into(),
                        "--aggregate".into(),
                        "--fast-unlock".into(),
                        "--coex-plan".into(),
                        "--he80".into(),
                    ]);
                    Some(true)
                };
                RadioLaunch {
                    radio_exe: self.radio_exe,
                    args,
                    stop_mode: self.stop_mode,
                    channel: preferred_channel,
                    width: 80,
                    awdld_he80,
                    awdl_single_stream: false,
                    awdl_no_ldpc: false,
                }
            }
            ("8086", "7A70" | "7AF0") if upper_id.contains("SUBSYS_00748086") => RadioLaunch {
                radio_exe: self.radio_exe,
                args: vec![
                    preferred_channel.to_string(),
                    "--width".into(),
                    "20".into(),
                    "--country".into(),
                    cc.into(),
                ],
                stop_mode: self.stop_mode,
                channel: preferred_channel,
                width: 20,
                awdld_he80: Some(false),
                awdl_single_stream: false,
                awdl_no_ldpc: false,
            },
            ("8086", _) => RadioLaunch {
                radio_exe: self.radio_exe,
                args: vec![
                    preferred_channel.to_string(),
                    "--width".into(),
                    "80".into(),
                    "--country".into(),
                    cc.into(),
                    "--tx-window".into(),
                    "64".into(),
                    "--aggregate".into(),
                    "--fast-unlock".into(),
                    "--coex-plan".into(),
                    "--he80".into(),
                ],
                stop_mode: self.stop_mode,
                channel: preferred_channel,
                width: 80,
                awdld_he80: Some(true),
                awdl_single_stream: false,
                awdl_no_ldpc: false,
            },

            ("14C3", "7902") => RadioLaunch {
                radio_exe: self.radio_exe,
                args: vec![
                    preferred_channel.to_string(),
                    "--width".into(),
                    "80".into(),
                    "--country".into(),
                    cc.into(),
                ],
                stop_mode: self.stop_mode,
                channel: preferred_channel,
                width: 80,
                awdld_he80: None,
                awdl_single_stream: true,
                awdl_no_ldpc: false,
            },
            ("14C3", "7925" | "0717") => {
                let ch = social_channel_44_149(preferred_channel);
                RadioLaunch {
                    radio_exe: self.radio_exe,
                    args: vec![
                        ch.to_string(),
                        "--width".into(),
                        "80".into(),
                        "--mt7925".into(),
                        "--country".into(),
                        cc.into(),
                        "--he80".into(),
                    ],
                    stop_mode: self.stop_mode,
                    channel: ch,
                    width: 80,
                    awdld_he80: Some(true),
                    awdl_single_stream: false,
                    awdl_no_ldpc: false,
                }
            }
            ("14C3", "7927" | "6639" | "0738") => {
                let ch = social_channel_44_149(preferred_channel);
                RadioLaunch {
                    radio_exe: self.radio_exe,
                    args: vec![
                        ch.to_string(),
                        "--width".into(),
                        "80".into(),
                        "--mt7927".into(),
                        "--country".into(),
                        cc.into(),
                        "--he80".into(),
                    ],
                    stop_mode: self.stop_mode,
                    channel: ch,
                    width: 80,
                    awdld_he80: Some(true),
                    awdl_single_stream: false,
                    awdl_no_ldpc: false,
                }
            }
            ("14C3", _) | ("0B48", _) => RadioLaunch {
                radio_exe: self.radio_exe,
                args: vec![
                    preferred_channel.to_string(),
                    "--width".into(),
                    "80".into(),
                    "--country".into(),
                    cc.into(),
                    "--he80".into(),
                ],
                stop_mode: self.stop_mode,
                channel: preferred_channel,
                width: 80,
                awdld_he80: None,
                awdl_single_stream: false,
                awdl_no_ldpc: false,
            },

            ("17CB", "1107") => {
                let ch = social_channel_44_149(preferred_channel);
                RadioLaunch {
                    radio_exe: self.radio_exe,
                    args: vec![
                        ch.to_string(),
                        "--width".into(),
                        "80".into(),
                        "--country".into(),
                        cc.into(),
                        "--instance".into(),
                        instance_id.to_string(),
                    ],
                    stop_mode: self.stop_mode,
                    channel: ch,
                    width: 80,
                    awdld_he80: Some(false),
                    awdl_single_stream: false,
                    awdl_no_ldpc: false,
                }
            }

            _ => RadioLaunch {
                radio_exe: self.radio_exe,
                args: vec![preferred_channel.to_string(), "--width".into(), "80".into()],
                stop_mode: self.stop_mode,
                channel: preferred_channel,
                width: 80,
                awdld_he80: None,
                awdl_single_stream: false,
                awdl_no_ldpc: false,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_all_supported_vendors_and_subsystems() {
        let rtl = match_adapter(RadioBus::Pci, "10ec", "c852", r"PCI\VEN_10EC&DEV_C852\1").unwrap();
        assert_eq!(rtl.radio_exe, "nekodrop-radio-rtl.exe");
        assert_eq!(rtl.stop_mode, StopMode::PipeClose);
        assert_eq!(
            rtl.plan_launch("10EC", "C852", "id", 149, "CN").args,
            vec!["149", "--width", "80"]
        );

        let rtl21 = match_adapter(RadioBus::Pci, "10EC", "C821", r"PCI\VEN_10EC&DEV_C821\1").unwrap();
        let p21 = rtl21.plan_launch("10EC", "C821", "id", 149, "US");
        assert_eq!(p21.width, 40);
        assert!(p21.awdl_no_ldpc);
        assert_eq!(p21.awdld_he80, Some(false));

        let ax210 = match_adapter(RadioBus::Pci, "8086", "2725", r"PCI\VEN_8086&DEV_2725\1").unwrap();
        assert!(ax210.concurrent_wifi);
        assert_eq!(ax210.radio_exe, "nekodrop-radio.exe");
        assert_eq!(ax210.stop_mode, StopMode::Quit);
        assert!(ax210.plan_launch("8086", "2725", "id", 149, "US").args.contains(&"--he80".into()));

        let sof = match_adapter(
            RadioBus::Pci,
            "8086",
            "7AF0",
            r"PCI\VEN_8086&DEV_7AF0&SUBSYS_00748086\1",
        )
        .unwrap();
        let p_sof = sof.plan_launch("8086", "7AF0", r"PCI\VEN_8086&DEV_7AF0&SUBSYS_00748086\1", 44, "US");
        assert_eq!(p_sof.width, 20);
        assert_eq!(p_sof.awdld_he80, Some(false));

        let be200 = match_adapter(RadioBus::Pci, "8086", "272B", r"PCI\VEN_8086&DEV_272B\1").unwrap();
        let p_be200 = be200.plan_launch("8086", "272B", "id", 149, "US");
        assert!(p_be200.args.contains(&"--bz-block-ack".into()));
        assert_eq!(p_be200.awdld_he80, Some(false));

        let be201 = match_adapter(
            RadioBus::Pci,
            "8086",
            "7740",
            r"PCI\VEN_8086&DEV_7740&SUBSYS_00E48086\1",
        )
        .unwrap();
        let p_be201 = be201.plan_launch("8086", "7740", r"PCI\VEN_8086&DEV_7740&SUBSYS_00E48086\1", 149, "US");
        assert!(p_be201.args.contains(&"--bz-block-ack".into()));
        assert!(!p_be201.args.contains(&"--tx-window".into()));

        let mt7925 = match_adapter(RadioBus::Pci, "14C3", "7925", "id").unwrap();
        let p_mt = mt7925.plan_launch("14C3", "7925", "id", 44, "CN");
        assert_eq!(p_mt.channel, 44);
        assert!(p_mt.args.contains(&"--mt7925".into()));

        let mt7902 = match_adapter(RadioBus::Pci, "14C3", "7902", "id").unwrap();
        assert!(mt7902.plan_launch("14C3", "7902", "id", 149, "US").awdl_single_stream);

        assert!(match_adapter(RadioBus::Pci, "17CB", "1107", r"PCI\VEN_17CB&DEV_1107&SUBSYS_FFFF0000\1").is_none());
        let qca = match_adapter(
            RadioBus::Pci,
            "17CB",
            "1107",
            r"PCI\VEN_17CB&DEV_1107&SUBSYS_80001EAC\1",
        )
        .unwrap();
        assert_eq!(qca.radio_exe, "nekodrop-radio-qca.exe");

        let usb_c811 = match_adapter(RadioBus::Usb, "0BDA", "C811", r"USB\VID_0BDA&PID_C811\1").unwrap();
        assert_eq!(usb_c811.proxy, ProxyKind::WinUsb);
        assert!(usb_c811.plan_launch("0BDA", "C811", "id", 149, "US").args.contains(&"VHT1SS_MCS9/40/SGI".into()));

        let aic = match_adapter(RadioBus::Usb, "A69C", "88DE", r"USB\VID_A69C&PID_88DE\1").unwrap();
        let p_aic = aic.plan_launch("A69C", "88DE", "USB\\VID_A69C&PID_88DE\\1", 149, "US");
        assert_eq!(p_aic.channel, 6);
        assert!(p_aic.awdl_single_stream);
    }
}
