# Smooth 简体中文快速上手

[English](README.md)

Smooth 是一款适用于 Windows 11 x64 的桌面外壳。浮动栏可以替代系统任务栏。点击中央胶囊，就能控制音乐、设置计时器、查看剪贴板内容和安排日程。

## 切换语言

点击胶囊，再点主面板右上角的齿轮，进入 **Settings → General → Language**，选择 **简体中文**。在简体中文系统上也可以保留默认的“自动”选项。

![常规设置中的语言选项](docs/images/zh-CN-settings.png)

也可以先退出 Smooth，再编辑 `%LOCALAPPDATA%\Smooth\config.toml`，将已有的 `[general]` 区段中的语言设置改为 `language = "zh-cn"`。改为 `"auto"` 即可恢复自动选择。

## 试用与退出

在 `smooth.exe` 所在文件夹打开 PowerShell。首次使用时建议运行 `.\smooth.exe --try`，这样可以保留 Windows 任务栏和系统快捷键。

| 操作 | 命令 |
| --- | --- |
| 试用 | `.\smooth.exe --try` |
| 退出当前实例 | `.\smooth.exe --quit` |
| 正常启动 | `.\smooth.exe` |
| 异常退出后恢复系统任务栏 | `.\smooth.exe --restore` |

从试用切换到正常模式前，请先退出当前实例。程序运行时再次启动会打开设置。

## 中文输入示例

| 输入位置 | 输入内容 | 效果 |
| --- | --- | --- |
| 开始菜单 | `计时10分钟` | 选中计时命令，按回车启动倒计时 |
| 主面板计时器 | `1小时30分` | 启动 90 分钟倒计时 |
| 待办事项 | `明天下午三点半开会` | 在日历中添加明天 15:30 的会议 |
| 日历 | `周五 14：30 复盘` | 在下一个周五 14:30 添加日程 |
| 开始菜单 | `蓝牙` | 查找 Windows 的“蓝牙和设备”设置 |

![中文主面板和日历](docs/images/zh-CN-home.png)

## 从源码构建

安装 [Rust](https://rustup.rs)、Visual Studio C++ 构建工具和 Windows SDK。在项目根目录打开 PowerShell，运行以下命令。

```powershell
cargo build --locked --release -p smooth-shell
.\target\release\smooth.exe --languages
.\target\release\smooth.exe --try
```

`--languages` 列出当前程序内置的语言。输出包含 `zh-CN` 时，即可使用简体中文。
