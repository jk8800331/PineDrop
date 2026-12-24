# PineDrop

由 **慧松云** 工作室发起的开源、跨平台（**Windows & macOS**）局域网即时聊天与高速文件传输工具——局域网直连，一拖即达。

- **局域网 P2P 直连优先**：零后台、零登录，打开即发现同局域网设备
- **本地安全配对**：6 位 SAS 安全校验码核对后写入本地信任列表，防陌生人误传
- **现代 Rust + Vue 3 架构**：`Tauri v2` + `Vue 3` + `TypeScript` + `Tailwind CSS v4` + `Rust Core`（`iroh` / `tokio` / `blake3` / `sqlx`）
- **预留服务器中转接口**：当前默认 `LanOnly`（纯局域网），底层已预留 `RelayConfig` 方便后续接入自建 `iroh-relay`

## 目录结构

```text
PineDrop/
├── Cargo.toml                  # Rust Workspace
├── crates/
│   ├── proto/                  # 共享二进制协议帧与安全校验工具
│   ├── core/                   # 无 UI 核心引擎（网络、配对、传输、SQLite）
│   ├── cli/                    # CLI 工具与内置 MCP stdio 服务（供本地 AI Agent 调用）
│   └── desktop/                # Tauri v2 桌面壳层与 IPC 桥接
├── ui/                         # Vue 3 + TS + Pinia + Tailwind + shadcn-vue 风格组件
├── AGENTS.md                   # AI Agent 开发与仓库规范
├── docs/
│   ├── architecture.md         # 详细架构设计文档
│   └── agent-mcp.md            # CLI 与 MCP 接入指南
└── .github/workflows/
    ├── ci.yml                  # GitHub Actions CI（UI + Win/macOS Rust 检查）
    └── release.yml             # 推送 v* 标签自动打包 Win .exe / Mac .dmg
```

## macOS 说明

- 推代码到 GitHub 后，执行 `git tag v0.1.0 && git push --tags` 即可自动触发 [release.yml](.github/workflows/release.yml)，在云端同时产出 Windows 与 macOS（Apple Silicon + Intel）安装包草稿。
- `crates/desktop/Info.plist` 已声明 `NSLocalNetworkUsageDescription`，兼容 macOS Sequoia+ 的局域网权限弹窗。
- 未进行 Apple 公证的开源测试包，首次打开时请在「系统设置 → 隐私与安全性」中点击“仍要打开”，或执行：`xattr -cr /Applications/PineDrop.app`。

## 快速开始

### 1. 前端界面预览（仅需 Node.js & pnpm）

```bash
cd ui
pnpm install
pnpm dev
```

在浏览器打开 `http://localhost:5173` 即可预览完整三栏桌面界面（内置局域网设备发现、6 位校验码配对和 100ms 节流文件传输模拟）。

### 2. 完整桌面端编译（需要 Rust & Tauri 环境）

- **Windows**：安装 [Rust (`rustup`)](https://rustup.rs/) 与 Visual Studio Build Tools（勾选 “Desktop development with C++”），WebView2 在 Win10/11 上默认已安装。
- **macOS**：安装 Rust 与 Xcode Command Line Tools（`xcode-select --install`）。

```bash
# 校验 Rust 工作区
cargo check --workspace

# 启动 Tauri v2 桌面端（开发模式）
cd crates/desktop
cargo install tauri-cli --version "^2" --locked
cargo tauri dev
```

## 开源路线图

- [x] 架构设计与 Cargo Workspace 分层骨架
- [x] Vue 3 + Tailwind v4 三栏桌面 UI（配对弹窗、拖拽发送遮罩、传输队列、设置与暗黑模式）
- [x] 接入 `iroh 1.7` + UDP 局域网自动发现、6 位 SAS 配对与 QUIC 实时聊天
- [x] 文件/文件夹递归传输、`.part` 断点续传、BLAKE3 校验与 100ms 节流进度流
- [x] 保存目录浏览修改与安全文件迁移（同盘秒移、跨盘复制删源、防覆盖）
- [x] 系统托盘常驻、原生系统通知与 Web Audio 多场景提示音
- [x] `pinedrop` CLI 与内置 **MCP stdio 服务**（详见 [docs/agent-mcp.md](docs/agent-mcp.md)）
- [ ] macOS 签名与公证、可选开启预留的 `iroh-relay` 跨网段中转模式

## 参与贡献

欢迎提交 Issue 和 PR，详见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 许可证

由 **慧松云** 开源维护，基于 [MIT License](LICENSE) 发布。
