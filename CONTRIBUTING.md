# 参与贡献

感谢你关注 **PineDrop**（慧松云开源项目）！本项目致力于打造轻量、安全、跨平台的局域网 IM 与文件传输工具。

## 分支与提交规范

- 默认主分支为 `main`，请基于 `main` 创建功能分支（如 `feat/mdns-discovery`、`fix/path-sanitize`）。
- 提交信息建议使用 Conventional Commits：
  - `feat: 新增局域网 mDNS 设备发现`
  - `fix: 修复 Windows 路径分隔符校验问题`
  - `docs: 更新架构文档`
  - `chore: 升级依赖版本`

## 本地自检

在发起 PR 前，请尽量通过以下检查：

```bash
# 前端类型检查与构建
cd ui
pnpm typecheck
pnpm build

# Rust 格式与工作区检查（安装 Rust 后）
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
```

## 代码分层约定

- `crates/proto`：只放跨端协议结构与纯函数（不要引入 UI 或平台特定依赖）。
- `crates/core`：保持无 UI，可独立编译测试。
- `crates/desktop`：Tauri v2 命令与事件桥接；不要把重计算或文件流逻辑放在前端。
- `ui/`：只通过 `src/lib/ipc.ts` 与 Rust 后端交互，方便浏览器预览模式与桌面模式无缝切换。
