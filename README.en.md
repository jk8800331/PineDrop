# PineDrop

[中文](README.md) | **English**

An open-source, cross-platform (**Windows & macOS**) LAN instant messenger and high-speed file transfer app built by **慧松云 (Huisongyun)** — direct over your local network, drag-and-drop ready.

## Features

- **LAN-first P2P direct transfer**: Zero backend, zero login. Powered by **`iroh 1.7` (QUIC + TLS 1.3 E2EE)** and UDP multicast/broadcast auto-discovery.
- **Local pairing trust**: First connection verifies a symmetric **6-digit SAS safety code** on both screens and persists trust in local SQLite.
- **Chat + native screenshots & annotation editor**: Encrypted 1v1 text messaging with `Delivered` ACKs, **native region screenshot capture** (Windows `ms-screenclip:` / macOS `screencapture` / Linux, with optional hide-window), plus a **WeChat-style annotation editor** (rectangle, arrow, brush, pixel mosaic, text, crop, 6 colors, stroke widths, undo, copy/save/send), `Ctrl+V` / `Cmd+V` image pasting, persistent thumbnails & lightbox, **quoted replies**, one-click copy, and resend on failure.
- **Profile cards & presence statuses**: Click any avatar in the device list or chat header to view device details (OS, LAN IP, fingerprint, copyable EndpointId, quick message/nudge/pair). Status dots show hover tooltips and custom status notes; click your own avatar to edit nickname, status note, and switch between **Online / Busy / Away / Invisible** in real time.
- **Window shake / nudge**: Classic LAN nudge with physical window vibration, UI shake animation, taskbar/Dock attention flash, dedicated chime, per-peer 3 s cooldown, and settings toggle/test button.
- **In-chat file transfer history**: Full transfer lifecycle persisted in SQLite (`transfers` table); filter chats with **All / Files / Images** tabs (file totals & image grid), inline progress bars, status badges, and direct Accept / Decline / Pause / Resume / Cancel / Open / Reveal actions inside chat bubbles.
- **High-speed file & folder transfers**: Drag-and-drop files or folders (preserving relative paths), dedicated `ALPN_FILE` streams, 1 MiB chunked streaming, `.part` resume offsets, **BLAKE3 integrity verification**, path-traversal protection, and 100 ms throttled progress updates via Tauri `Channel`.
- **Customizable keyboard shortcuts**: Configure **send message mode** (`Enter` or `Ctrl/⌘+Enter`, IME-safe) and record custom **screenshot** (default `Ctrl+Shift+S`) and **nudge** shortcuts with reset, clear, and conflict detection right in Settings.
- **Configurable download directory & safe migration**: Pick a folder natively and optionally move existing files (same-volume rename, cross-volume copy + remove, blocks nesting inside itself, auto-renames collisions).
- **Desktop polish**: System tray close-to-tray, native OS notifications, subtle synthesized Web Audio chimes, light/dark themes, and **Chinese / English (`zh-CN` / `en`)** UI switching.
- **AI Agent ready (CLI + MCP)**: Ships with the `pinedrop` CLI and a built-in **MCP stdio server** so local AI agents (Claude Desktop, Cursor, Antigravity, OpenCode, etc.) can send/receive messages and files directly.
- **Optional self-hosted relay**: Defaults to `LanOnly`. Settings now support `LanOnly` / `Hybrid` / `RelayOnly` and custom `iroh-relay` URLs; see [deploy/](deploy/) for a ready-to-run Docker Compose setup.
- **LAN Toolbox**: Built-in **Phone QR Drop** server (scan QR in any mobile browser to upload/download without installing an app), **multi-peer broadcast**, and **manual IP probe / direct address connect** for strict corporate Wi-Fi.
- **Power-user polish**: Unread badges + tray tooltip count, launch on startup / start minimized to tray, in-chat search / Markdown export / clear, transfer pause/resume + upload speed limit, **BLAKE3 instant-send dedup**, and open/reveal completed files.

## Quick Start

### UI Preview (Node.js & pnpm only)

```bash
cd ui
pnpm install
pnpm dev
```

### Full Build & Tests (Rust + Tauri v2)

```bash
cargo fmt --all -- --check
cargo test -p lan-im-proto -p lan-im-core -p pinedrop-cli
cargo check --workspace
cargo build -p lan-im-desktop
```

### CLI & MCP Server

```bash
cargo build --release -p pinedrop-cli
pinedrop status --json
pinedrop peers --wait 3 --json
pinedrop send-file "Alice-Mac" ./report.pdf --wait --json
```

See [docs/agent-mcp.md](docs/agent-mcp.md) for MCP client configuration examples.

## License

Open-sourced by **慧松云** under the [MIT License](LICENSE).
