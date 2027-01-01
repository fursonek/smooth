# Smooth · 隔空投送 / AirDrop

## 首次使用

Smooth 主程序保持纯净通用，可单独使用；应用内更新只更新主程序。已有兼容的 `SmoothAirDropRadio` 服务时请跳过安装，保持 Smooth 普通权限运行。

无线扩展（`extras/airdrop`）作为可选伴侣，支持 Windows x64 下多款主流 PCIe 与 USB 无线网卡（需在 DriverStore 中具备受信任的对应代理驱动，要求标准 Windows 与 Program Files 路径；ARM64 主程序不附带无线扩展）：

- **Intel PCIe**：AX200 / AX201 / AX210 / AX211 / BE200 / BE201 / Qu / QuZ（`nekodrop-radio.exe`），9xxx / 8265（`nekodrop-radio-iwm.exe`）
- **Realtek PCIe**：RTL8852CE / RTL8852BE / RTL8822CE / RTL8821CE（`nekodrop-radio-rtl.exe`），RTL8922AE（`nekodrop-radio-rtw89.exe`）
- **MediaTek / AMD RZ PCIe**：MT7902 / MT7925 / RZ717 / MT7927 / RZ738（`nekodrop-radio-mt.exe`），MT7921 / MT7922（`nekodrop-radio-mtk.exe`）
- **Qualcomm PCIe**：WCN7850 指定子系统（`nekodrop-radio-qca.exe`）
- **USB 无线网卡**：RTL8822BU/CU / RTL8821CU / RTL8851BU 等（`nekodrop-radio-rtl.exe`），AIC8800DC（`nekodrop-radio-aic.exe`）

1. 从发布页下载对应版本的 `Smooth-*-Win64.zip`，使用 `Get-FileHash` 比对 `SHA256SUMS.txt` 后解压到本地目录（或使用独立伴侣仓库 [smooth-airdrop](https://github.com/SharkChili77/smooth-airdrop) 构建安装）。
2. 准备与 [NekoDrop 3.8.5+](https://github.com/zheznanohana/nekodrop/releases) 匹配的官方运行时。安装脚本默认读取 `C:\Program Files\nekodrop`，也可将 `awdl\` 与你本机网卡对应的 `radio\nekodrop-radio*.exe`（及 `radio\firmware\`，如有）放入解压后的 `AirDrop\runtime`。确认系统已有受信任的代理驱动。请勿关闭驱动签名检查或另行信任不明证书。扩展不安装驱动，第三方运行时及其安装要求由原项目提供。
3. 结束传输，恢复 Wi-Fi，退出 Smooth 和使用同一无线网卡的其他程序。进入解压后的 AirDrop 目录，在普通权限的 64 位 Windows PowerShell 5.1 中执行 `.\Install-SmoothAirDrop.ps1 -Check`。如果校验失败，停止安装。请遵守本机脚本策略。
4. 使用运行 Smooth 的同一个本地管理员账户，打开无配置文件的 64 位 Windows PowerShell 5.1（管理员），进入同一目录并执行 `.\Install-SmoothAirDrop.ps1`。安装器拒绝覆盖已有服务。关闭管理员窗口，正常启动 `smooth.exe`。
5. 拖文件靠近底部液态玻璃球吸收：支持按住 `Shift` 连续多次拖入多个文件（`+N` 累计），松开后自动弹出设备列表集中投送；也可以点击胶囊展开详情与历史记录。有线联网时默认尝试常驻，默认接收目录为 `Downloads\AirDrop`。

## First use

The main Smooth app stays clean and standalone, and the in-app updater replaces only Smooth. Skip companion installation if a compatible `SmoothAirDropRadio` service is already installed, and always run Smooth unelevated.

The optional companion add-on (`extras/airdrop`) supports multiple Wi-Fi chipsets on x64 Windows with standard system paths and a matching trusted proxy driver already staged in DriverStore (ARM64 builds exclude this add-on):

- **Intel PCIe**: AX200 / AX201 / AX210 / AX211 / BE200 / BE201 / Qu / QuZ (`nekodrop-radio.exe`), 9xxx / 8265 (`nekodrop-radio-iwm.exe`)
- **Realtek PCIe**: RTL8852CE / RTL8852BE / RTL8822CE / RTL8821CE (`nekodrop-radio-rtl.exe`), RTL8922AE (`nekodrop-radio-rtw89.exe`)
- **MediaTek / AMD RZ PCIe**: MT7902 / MT7925 / RZ717 / MT7927 / RZ738 (`nekodrop-radio-mt.exe`), MT7921 / MT7922 (`nekodrop-radio-mtk.exe`)
- **Qualcomm PCIe**: WCN7850 verified subsystems (`nekodrop-radio-qca.exe`)
- **USB adapters**: RTL8822BU/CU / RTL8821CU / RTL8851BU (`nekodrop-radio-rtl.exe`), AIC8800DC (`nekodrop-radio-aic.exe`)

1. Download `Smooth-*-Win64.zip` from the release page, verify its SHA-256 against `SHA256SUMS.txt`, and extract it locally (or build from [smooth-airdrop](https://github.com/SharkChili77/smooth-airdrop)).
2. Supply the matching [NekoDrop 3.8.5+](https://github.com/zheznanohana/nekodrop/releases) runtime files (`awdl\awdld.exe`, `awdl\wintun.dll`, your adapter's `radio\nekodrop-radio*.exe`, and optional `radio\firmware\`) under `C:\Program Files\nekodrop` or `AirDrop\runtime` in the extracted package. No drivers are installed by this package; keep signature enforcement enabled.
3. Finish transfers, restore Wi-Fi, and close Smooth and any competing radio software. From the extracted AirDrop directory, run `.\Install-SmoothAirDrop.ps1 -Check` in unelevated 64-bit Windows PowerShell 5.1 and stop on any error.
4. Open 64-bit Windows PowerShell 5.1 without profiles as administrator under the same account that runs Smooth, run `.\Install-SmoothAirDrop.ps1`, then close the elevated window and start `smooth.exe` normally. Existing services are never overwritten.
5. Drag files near the bottom Liquid Glass drop orb to absorb them—hold `Shift` to batch multiple drops (`+N`) before releasing to choose a recipient—or click the capsule for details and transfer history. Ethernet enables resident mode by default, and received files save to `Downloads\AirDrop`.

## 组件和权限 / Components and permissions

- `awdl\awdld.exe`
- `awdl\wintun.dll`
- 匹配当前网卡的 `radio\nekodrop-radio*.exe`（及 `radio\firmware\`，若存在）

安装器对 `airdrop-send.exe`、`awdl\awdld.exe`、`awdl\wintun.dll` 与 `radio\nekodrop-radio-rtl.exe` 校验固定哈希，并校验当前检测网卡所需后端与已暂存的代理驱动。按需启动的 `LocalSystem` 服务只负责无线网卡，文件读写由普通用户进程处理。

The installer verifies pinned hashes for `airdrop-send.exe`, `awdl\awdld.exe`, `awdl\wintun.dll`, and `radio\nekodrop-radio-rtl.exe`, and stages only the matched radio backend verified against an existing DriverStore proxy. The demand-start `LocalSystem` service handles the radio only; files are handled under the interactive account.

[配套程序来源与许可 / Companion provenance and licenses](../extras/airdrop/NOTICE.md)
