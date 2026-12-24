# 局域网 IM 与文件传输（飞鸽类）架构设计文档

> **状态**：已定稿（MVP 阶段）  
> **目标平台**：Windows 10/11 & macOS（Intel / Apple Silicon）  
> **核心策略**：局域网 P2P 直连优先 · 本地配对信任 · 无后台/无登录 · 预留服务器中转接口

---

## 1. 技术栈选型

| 层级 | 技术 | 说明 |
| :--- | :--- | :--- |
| **桌面壳层** | **Tauri v2** | 复用系统 WebView（Win WebView2 / macOS WKWebView），托盘、原生通知、文件/文件夹拖拽 |
| **前端 UI** | **Vue 3** (`<script setup>` + TS) + **Vite** + **Pinia** | 细粒度响应式，适合聊天流与高频传输进度条局部刷新 |
| **样式与组件** | **Tailwind CSS v4** + **`shadcn-vue` 风格组件** + **`lucide-vue-next`** | 现代轻盈桌面工具质感（支持浅/深色主题），零冗余组件库包袱 |
| **核心引擎 (`crates/core`)** | **Rust** + **`tokio`** | 无 UI 纯引擎层，未来可扩展 CLI / Linux / 移动端 |
| **P2P 网络传输** | **`iroh`**（预留自建 `iroh-relay` 接口） | 基于 QUIC + TLS 1.3（含 E2EE），内置 mDNS 局域网发现；当前默认仅局域网直连 |
| **协议序列化** | **`postcard`** | 轻量紧凑二进制帧协议 |
| **文件校验/续传** | **`blake3`** | 高速完整性校验 + 分块断点续传 |
| **本地持久化** | **`sqlx` + SQLite** | 聊天记录、已配对信任设备、传输断点状态、个人配置 |

---

## 2. 架构分层图

```mermaid
flowchart TB
    subgraph UI["ui/ (Vue 3 + TS + Pinia + Tailwind + shadcn-vue)"]
        Sidebar["左侧：在线设备 / 已配对列表"]
        Chat["中间：聊天气泡 / 输入框 / 拖拽遮罩"]
        Transfers["右侧抽屉：传输任务队列 / 进度"]
    end

    subgraph Desktop["crates/desktop/ (Tauri v2 壳层)"]
        Cmds["invoke() Commands"]
        Events["emit() 事件 & Channel 节流进度流 (100ms)"]
        Tray["托盘 / 通知 / 原生对话框"]
    end

    subgraph Core["crates/core/ (纯 Rust 引擎)"]
        Net["网络传输层 (iroh Endpoint + mDNS)"]
        Pair["配对信任管理 (6 位配对码 / 指纹)"]
        Xfer["文件传输引擎 (分块 / BLAKE3 / .part 续传)"]
        Store["SQLite 存储层"]
        RelayHook["预留：RelayConfig (relay_url / relay_only)"]
    end

    subgraph Proto["crates/proto/ (共享协议)"]
        Frames["ControlFrame / FileStreamHeader / Types"]
    end

    UI <--> Desktop
    Desktop <--> Core
    Core --- Proto
```

---

## 3. 局域网发现与本地配对流程（无后台、无需登录）

每台客户端首次启动时：
1. 生成本地唯一的 **Ed25519 密钥对**（持久化于系统应用数据目录），其公钥即为设备唯一身份 **`EndpointId`**。
2. 生成随机/可编辑的 **昵称** 与 **6 位本地配对码**（也可随时刷新）。
3. 通过 **`iroh` mDNS**（局域网组播）广播自身存在（仅包含 `EndpointId`、昵称、系统类型、是否需要配对）。

### 配对握手流程（防陌生人骚扰与中间人）
1. 设备 A 在局域网列表中看到设备 B，点击 **「配对」**。
2. A 向 B 发起 QUIC 控制流，发送 `PairRequest { nickname, os, fingerprint_short }`。
3. B 弹出配对确认框，**同时展示双方 4–6 位安全校验码（由双方公钥派生的 SAS 码）**；用户输入或点击「信任并配对」。
4. B 回复 `PairAccept`（或 `PairReject`）。
5. 双方将该 `EndpointId` 写入本地 SQLite **`trusted_peers`** 表；此后聊天与传文件免重复验证，并可按设备设置「自动接收小文件」。

> **预留服务器中转扩展点**：`NetworkConfig` 中预留：
> ```rust
> pub struct RelayConfig {
>     pub mode: RelayModeConfig, // LanOnly（默认）| Hybrid | RelayOnly
>     pub relay_urls: Vec<String>,
>     pub auth_token: Option<String>,
> }
> ```
> 当前版本默认 `RelayModeConfig::LanOnly`（不连接任何公网中转服务器）。未来只需填入自建 `iroh-relay` 地址即可平滑开启跨网段/外网中转，**协议层与 UI 层无需大改**。

---

## 4. 协议设计（`crates/proto`）

一条 QUIC 连接按 **ALPN** 拆分为两类流，避免传大文件卡死聊天：

- **控制 / 聊天流 (`lan-im/ctrl/1`)**（长度前缀 + `postcard` 帧）
  - `PairRequest` / `PairAccept` / `PairReject` / `Unpair`
  - `Hello`（在线心跳、昵称变更同步）
  - `ChatText { msg_id, ts_ms, text, reply_to? }`
  - `ChatAck { msg_id, status: Delivered | Read }`
  - `FileOffer { task_id, items: Vec<FileItem>, total_bytes }`
  - `FileAccept { task_id, accepted_offsets: Vec<u64> }` / `FileReject { task_id, reason? }`
  - `FileCancel { task_id }`
- **文件传输流 (`lan-im/file/1`)**（每项任务独立双向流）
  - 流头：`FileStreamHeader { task_id, file_index, offset, chunk_size }`
  - 流体：原始字节流（默认 **1 MB** 分块），接收端写入 `<target>.part`，收完校验 **BLAKE3** 后原子重命名。
  - **路径安全**：接收端严格拒绝包含 `..`、绝对路径或盘符逃逸的 `rel_path`，同名文件自动重命名（如 `report (1).pdf`）。

---

## 5. Rust ↔ Vue 3 交互契约

- **`invoke()`（前端 → Rust）**：`get_profile` / `update_nickname` / `list_peers` / `request_pair` / `respond_pair` / `send_text` / `list_messages` / `send_files` / `accept_transfer` / `reject_transfer` / `cancel_transfer` / `open_in_folder`
- **`app.emit()`（Rust → 前端，低频离散事件）**：`peer-discovered` / `peer-updated` / `peer-offline` / `pair-requested` / `pair-updated` / `message-received` / `message-ack` / `transfer-offered`
- **`tauri::ipc::Channel`（Rust → 前端，高频节流流）**：`transfer-progress`（Rust 侧每 **100 ms** 聚合推送一次 `{ taskId, bytesDone, totalBytes, speedBps, status }`），**文件字节流永不经过 WebView**。

---

## 6. 仓库目录结构

```text
局域网IM/
├── Cargo.toml                 # Cargo Workspace
├── crates/
│   ├── proto/                 # 协议帧与公共类型（serde + postcard）
│   ├── core/                  # 网络(iroh/mDNS)、配对、传输引擎、SQLite、Relay 预留配置
│   └── desktop/               # Tauri v2 入口、commands、events、托盘
├── ui/                        # Vue 3 + TS + Pinia + Tailwind + shadcn-vue 风格组件
│   ├── src/
│   │   ├── components/ui/     # 基础 UI 原语（Button / Dialog / Badge / Progress / ...）
│   │   ├── components/        # 设备栏、聊天气泡、配对弹窗、传输抽屉
│   │   ├── stores/            # Pinia：app / peers / chat / transfers
│   │   └── lib/ipc.ts         # Tauri invoke / event / channel 类型封装
│   └── package.json
└── docs/
    └── architecture.md        # 本文档
```

---

## 7. 跨平台权限与工程注意

- **macOS (Sequoia+)**：`Info.plist` 需声明 `NSLocalNetworkUsageDescription` 与 Bonjour 服务类型，否则 mDNS 发现会被系统拦截。
- **Windows**：安装时可提示放行局域网防火墙（Private Network）入站规则；WebView2 为 Windows 10/11 默认组件。
- **后续预留**：如需开启跨网段中转，只需补充 `deploy/`（`iroh-relay` + `Caddy`）并在 `RelayConfig` 中注入地址与可选 Token。

---

## 8. 里程碑

- **M1（工程骨架 + 可运行界面）**：Workspace 分层、协议定义、SQLite 表结构、`core` 骨架、Vue 3 三栏桌面界面（含 Mock/预览切换）。
- **M2（局域网发现 + 配对）**：接入 `iroh` + mDNS 自动发现、SAS 校验码配对弹窗与信任列表持久化。
- **M3（聊天 + 单文件/文件夹传输）**：1v1 文本聊天、拖拽发送、接收确认、100ms 节流进度条、BLAKE3 校验与 `.part` 断点续传。
- **M4（打磨与预留中转）**：系统托盘、原生通知、浅/深色主题、macOS/Win 打包验证；中转配置开关接入设置页。
