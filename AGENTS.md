# AGENTS.md — PineDrop 开发与 Agent 协作指南

本项目是由 **慧松云** 开源的跨平台（Windows & macOS）局域网直连 IM 与高速文件传输工具（Rust + Tauri v2 + Vue 3）。

## 仓库分层

- `crates/proto`：共享协议帧（`ControlFrame`、`FileStreamHeader`、`DiscoveryBeacon`）、SAS 校验码、防路径穿越工具（纯函数，无 UI/平台依赖）
- `crates/core`：无 UI 核心引擎（`iroh 1.7` QUIC + UDP 局域网发现 + SQLite + `.part` 续传 + BLAKE3 + 预留 `RelayConfig`）
- `crates/cli`：`pinedrop` 命令行工具与内置 **MCP stdio 服务**（`pinedrop mcp`），供本地 AI Agent 直接收发消息/文件
- `crates/desktop`：Tauri v2 桌面壳层、原生通知、文件/目录选择、事件与 100ms 节流进度流桥接
- `ui/`：Vue 3 + TypeScript + Pinia + Tailwind CSS v4 + `shadcn-vue` 风格组件

## 常用校验命令

```bash
# Rust 格式、检查与测试
cargo fmt --all -- --check
cargo test -p lan-im-proto -p lan-im-core -p pinedrop-cli
cargo check --workspace

# 前端类型检查与构建
cd ui && pnpm build
```

## 开发约定

1. **保持核心无 UI**：所有网络、加密、存储、文件迁移逻辑必须落在 `crates/core`，不要放进前端 JS 或 `crates/desktop`。
2. **文件字节流不经 WebView**：桌面端通过 `tauri::ipc::Channel` 仅推送 100ms 节流进度。
3. **MCP stdio 纯净输出**：`crates/cli` 的日志必须始终输出到 `stderr`，确保 `stdout` 仅输出合法 JSON / JSON-RPC 2.0。
4. **安全底线**：接收端路径必须经过 `sanitize_rel_path`；目录迁移拒绝迁入自身子目录且同名文件自动编号不覆盖。
5. **分支规范**：功能开发在 `feat/*` 分支完成、通过校验后再合入 `main`。
