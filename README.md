# PineDrop

**中文** | [English](README.en.md)

由 **慧松云** 工作室发起并开源的跨平台（**Windows & macOS**）局域网即时聊天与高速文件传输工具——局域网直连，一拖即达。

## 核心特性

- **局域网 P2P 直连优先**：零后台、零登录，基于 **`iroh 1.7`（QUIC + TLS 1.3 E2EE）** 与 UDP 组播/广播自动发现，开机即互联。
- **本地安全配对**：首次连接通过 **6 位 SAS 安全校验码** 双向核对，信任后写入本地 SQLite，防陌生人误传与中间人伪造。
- **即时聊天 + 原生截图与微信级标注编辑器**：支持 1v1 加密文本聊天、送达回执（`Delivered` ACK）、**跨平台原生截图**（Windows `ms-screenclip:` / macOS `screencapture` / Linux，可选截图时隐藏主窗口）；截图后自动打开**标注编辑器**，支持**矩形、箭头、画笔、马赛克、文字标注、裁剪**、6 色色板、笔触粗细、撤销（`Ctrl+Z`）、复制/保存与完成直发；同时支持 `Ctrl+V` / `Cmd+V` 粘贴截图、持久化缩略图与灯箱放大、**引用回复**（点击跳转高亮）、一键复制与失败重发。
- **个人资料卡与在线状态**：点击设备列表或聊天顶部头像可查看设备资料（OS、IP、指纹、可复制 EndpointId、快捷发消息/抖一抖/配对）；在线状态圆点带悬停提示与状态签名，点击本机头像可修改昵称、切换**在线 / 忙碌 / 离开 / 隐身**（隐身对他人显示离线但仍可收发消息）并实时同步给局域网设备。
- **窗口抖动提示（Nudge）**：局域网经典「抖一抖」提醒，触发窗口衰减振动、界面抖动动画、任务栏/程序坞提醒与专属提示音；内置 3 秒/设备防刷屏冷却，可在设置中开关并一键测试。
- **聊天记录内完整文件发送记录**：基于 SQLite `transfers` 表持久化文件收发全生命周期状态；聊天顶部提供 **「全部 / 文件 / 图片」** 筛选视图（文件统计、图片网格），文件气泡内直接显示方向、实时状态与进度条，并支持内联接收/拒绝/暂停/继续/取消/打开/定位。
- **高速文件与文件夹传输**：拖拽即发、递归展开文件夹并保留相对路径、`ALPN_FILE` 独立流、1 MiB 分块流式读写、`.part` 断点续传、**BLAKE3 完整性校验**、防路径穿越与重名自动编号，进度经 Tauri `Channel` 100ms 节流推送（文件字节流永不经过 WebView）。
- **自定义快捷键设置**：设置页支持切换**发送消息快捷键**（`Enter` 或 `Ctrl/⌘+Enter`，内置中文输入法防误发），并支持按键录制、重置、清空及冲突校验自定义**截图快捷键**（默认 `Ctrl+Shift+S`）与**窗口抖动快捷键**。
- **保存目录修改与安全迁移**：支持原生目录选择与 SQLite 持久化；更改目录时可选迁移旧文件（同盘秒移、跨盘复制后删除源、拒绝迁入自身子目录、同名自动编号不覆盖）。
- **桌面级常驻体验**：系统托盘常驻（关闭窗口自动隐藏到托盘后台接收）、原生系统通知、纯 Web Audio 合成多场景轻柔提示音（支持一键试听）、浅色/深色主题。
- **AI Agent 原生友好（CLI + MCP）**：内置 **`pinedrop`** 命令行工具与 **MCP stdio 服务**，让 Claude Desktop / Cursor / Antigravity / OpenCode 等本地 Agent 直接收发局域网消息与文件。
- **预留/可选服务器中转**：默认 `LanOnly`（纯局域网），设置页已支持切换 `LanOnly` / `Hybrid` / `RelayOnly` 并填入自建 `iroh-relay` 地址；[deploy/](deploy/) 提供一键 Docker Compose 部署包。
- **局域网工具箱（免装 App 扫码 + 群发 + 手动直连）**：内置手机浏览器 **QR 扫码快传服务**（无需装 App，扫描二维码即可上传/下载文件）、**一键群发广播**、**手动 IP 探测/直连地址连接**（兼容禁用组播/广播的公司网络）。
- **传输进阶与日常体验**：未读消息红点与托盘未读提示、开机自启与静默启动到托盘、聊天记录搜索/导出 Markdown/清空、传输队列暂停/继续与上传限速、**BLAKE3 秒传去重**、完成后一键打开/定位文件。

## 技术栈

- **桌面端壳层**：`Tauri v2`（系统托盘、原生通知、文件/目录对话框、跨平台打包）
- **前端界面**：`Vue 3`（`<script setup>` + TS）+ `Pinia` + `Tailwind CSS v4` + `shadcn-vue` 风格组件 + `lucide-vue-next`
- **Rust 核心引擎**：`iroh 1.7` + `tokio` + `postcard` + `blake3` + `sqlx`（SQLite）+ `clap`

## 目录结构

```text
PineDrop/
├── Cargo.toml                    # Rust Workspace
├── AGENTS.md                     # AI Agent 开发与仓库规范
├── crates/
│   ├── proto/                    # 共享二进制协议帧、SAS 校验码、路径安全校验
│   ├── core/                     # 无 UI 核心引擎（iroh、发现、配对、传输、迁移、SQLite）
│   │   └── tests/p2p_loopback.rs # 双节点真实 iroh QUIC 回环端到端测试
│   ├── cli/                      # pinedrop CLI 工具与内置 MCP stdio 服务
│   └── desktop/                  # Tauri v2 桌面壳层、系统托盘、通知与 IPC 桥接
├── ui/                           # Vue 3 + TS + Pinia + Tailwind 前端
├── docs/
│   ├── architecture.md           # 详细架构设计文档
│   └── agent-mcp.md              # CLI 与 MCP 接入指南
└── .github/workflows/
    ├── ci.yml                    # CI（UI 构建 + Win/macOS Rust 检查与测试）
    └── release.yml               # 推送 v* 标签自动打包 Win .exe / Mac .dmg
```

## 快速开始

### 1. 前端界面预览（仅需 Node.js & pnpm）

```bash
cd ui
pnpm install
pnpm dev
```

浏览器打开 `http://localhost:5173` 即可预览完整三栏桌面界面（内置模拟局域网设备、6 位校验码配对、截图粘贴预览与 100ms 节流进度条）。

### 2. 完整桌面端开发与测试（需要 Rust & Tauri 环境）

- **Windows**：安装 [Rust (`rustup`)](https://rustup.rs/) 与 Visual Studio Build Tools 2022（勾选 `MSVC v143` + `Windows 11 SDK`），Win10/11 默认已自带 WebView2。
- **macOS**：安装 Rust 与 Xcode Command Line Tools（`xcode-select --install`）。

```bash
# 运行格式检查、单元测试与真实双节点 iroh 回环集成测试
cargo fmt --all -- --check
cargo test -p lan-im-proto -p lan-im-core -p pinedrop-cli
cargo check --workspace

# 编译桌面端（可在同机通过 PINEDROP_PROFILE 双开测试）
cargo build -p lan-im-desktop
```

Windows 同机双开联调示例（需先在 `ui/` 启动 `pnpm dev`）：

```powershell
# 终端 1
$env:PINEDROP_PROFILE="alice"; .\target\debug\lan-im-desktop.exe

# 终端 2
$env:PINEDROP_PROFILE="bob"; .\target\debug\lan-im-desktop.exe
```

### 3. CLI 与 MCP 服务

```bash
cargo build --release -p pinedrop-cli
pinedrop status --json
pinedrop peers --wait 3 --json
pinedrop send-file "林工的 MacBook Pro" ./report.pdf --wait --json
```

在 MCP 客户端中将 `pinedrop mcp` 配置为 stdio 服务即可让本地 Agent 直接调用局域网消息与文件传输工具，完整配置见 [docs/agent-mcp.md](docs/agent-mcp.md)。桌面端 **设置 → AI Agent 接入（MCP）** 提供总开关与分项权限（读状态 / 发文字 / 发文件 / 收文件 / 配对与目录），保存后对本机所有 Agent 立即生效。

## macOS 说明

- 推送 `v*` 标签（如 `git tag v0.1.1 && git push --tags`）即可触发 [release.yml](.github/workflows/release.yml)，由 GitHub Actions 自动产出 Windows（`.exe`/`.msi`）与 macOS（Apple Silicon / Intel `.dmg`）安装包草稿。
- `crates/desktop/Info.plist` 已声明 `NSLocalNetworkUsageDescription` 与 `_pinedrop._udp`，适配 macOS Sequoia+ 本地网络权限要求。
- 未进行 Apple 公证的开源测试包，首次打开请在「系统设置 → 隐私与安全性」点击“仍要打开”，或执行：`xattr -cr /Applications/PineDrop.app`。

## 路线图

- [x] 架构设计与 Cargo Workspace 分层骨架
- [x] Vue 3 + Tailwind v4 三栏桌面 UI（配对弹窗、拖拽发送遮罩、传输队列、设置与浅/深色主题）
- [x] `iroh 1.7` + UDP 局域网自动发现、6 位 SAS 配对与 1v1 加密聊天（含 `Delivered` 回执）
- [x] 文件/文件夹递归传输、`.part` 断点续传、BLAKE3 校验与 100ms 节流进度流
- [x] 原生截图、微信风格标注编辑器（画笔/马赛克/裁剪/文字/箭头）、持久化缩略图与灯箱放大
- [x] 点击头像查看资料卡、在线状态提示与状态切换（在线/忙碌/离开/隐身）
- [x] 窗口抖动提示（Nudge）、冷却防刷屏与专属提示音
- [x] 聊天记录内完整文件发送记录（SQLite 持久化、全部/文件/图片筛选、内联操作）
- [x] 消息引用回复、一键复制、失败重发与自定义快捷键设置
- [x] 保存目录浏览修改与安全文件迁移（同盘秒移、跨盘复制删源、防覆盖）
- [x] 系统托盘常驻、原生系统通知与 Web Audio 多场景提示音
- [x] `pinedrop` CLI、内置 MCP stdio 服务与 `AGENTS.md`
- [x] 双节点真实 `iroh` QUIC 回环集成测试（CI 自动运行）
- [ ] macOS 开发者签名与公证、可选开启预留的 `iroh-relay` 跨网段中转模式

## 参与贡献

欢迎提交 Issue 和 PR，详见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 许可证

由 **慧松云** 开源维护，基于 [MIT License](LICENSE) 发布。
