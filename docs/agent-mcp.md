# PineDrop CLI 与 MCP 接入指南

`pinedrop` 是与桌面端共享同一套 `crates/core`（`iroh 1.7` QUIC + SQLite + BLAKE3）的无界面命令行工具，既适合脚本自动化，也内置 **MCP（Model Context Protocol）stdio 服务**，让本地 AI Agent 直接收发局域网消息与文件。

## 编译

```bash
cargo build --release -p pinedrop-cli
# 产物：target/release/pinedrop（Windows 为 pinedrop.exe）
```

## CLI 常用命令（全部支持 `--json` 输出）

```bash
# 查看本机设备信息、指纹与保存目录
pinedrop status --json

# 扫描局域网在线与已配对设备
pinedrop peers --wait 3 --json

# 向设备发起 6 位 SAS 安全校验码配对
pinedrop pair "林工的 MacBook Pro"

# 发送 1v1 局域网消息
pinedrop send-text "林工的 MacBook Pro" "构建产物已生成，马上发你" --json

# 发送文件（加 --wait 可等待对方接收完成）
pinedrop send-file "林工的 MacBook Pro" ./dist/app.zip --wait --json

# 监听并自动接收文件
pinedrop receive --auto-accept --timeout 120 --json

# 修改保存目录并迁移旧文件
pinedrop set-download-dir D:\PineDropFiles --migrate --json
```

> 可通过环境变量 `PINEDROP_PROFILE=agent` 给 AI Agent 分配独立身份与数据库（不与桌面端冲突）。

## MCP 配置示例

在 **Claude Desktop / Cursor / Antigravity / OpenCode / Windsurf** 的 MCP 配置中加入：

```json
{
  "mcpServers": {
    "pinedrop": {
      "command": "D:/claude-project/局域网IM/target/release/pinedrop.exe",
      "args": ["mcp"],
      "env": {
        "PINEDROP_PROFILE": "agent"
      }
    }
  }
}
```

### 已暴露的 MCP Tools

- `pinedrop_status`：查看本机身份、指纹、保存目录、偏好与当前 MCP 权限
- `pinedrop_list_peers`：发现并列出局域网在线/已信任设备
- `pinedrop_request_pair`：发起 6 位校验码配对
- `pinedrop_send_text`：发送局域网加密聊天消息
- `pinedrop_list_messages`：读取本地聊天记录
- `pinedrop_send_files`：发送一个或多个本地文件（带 BLAKE3 校验）
- `pinedrop_accept_transfer` / `pinedrop_reject_transfer`：接收或拒绝文件传输
- `pinedrop_set_download_dir`：修改保存目录并可选迁移旧文件

## 开关与权限

桌面端 **设置 → AI Agent 接入（MCP）** 里有一个总开关和五项权限，对应上表工具的分组：

| 权限 | 工具 |
| --- | --- |
| 读取状态、设备列表与聊天记录 | `pinedrop_status`、`pinedrop_list_peers`、`pinedrop_list_messages` |
| 发送文字消息 | `pinedrop_send_text` |
| 发送文件 | `pinedrop_send_files` |
| 接收 / 拒绝文件传输 | `pinedrop_accept_transfer`、`pinedrop_reject_transfer` |
| 发起配对、修改保存目录 | `pinedrop_request_pair`、`pinedrop_set_download_dir` |

- 这些设置保存在**机器级**策略文件里（数据根目录下的 `mcp-policy.json`），对本机所有 `pinedrop mcp` 进程生效，包括用 `PINEDROP_PROFILE` 另起身份的 Agent。没有装桌面端的机器可以直接编辑该文件。
- `pinedrop mcp` 每处理一个请求都会重新读取策略，保存后对**正在运行**的 Agent 立即生效，不需要重启 Agent。
- 总开关关闭时，`initialize` 直接返回错误说明原因；被禁用的工具不会出现在 `tools/list` 里，直接调用也会被拒绝。
- 策略只在工具调用被放行时才启动网络引擎，关闭状态下 `pinedrop mcp` 不联网、不打开任何身份的数据库。
- 默认全部允许，所以升级到带此功能的版本不会影响已经在用 MCP 的 Agent；策略文件缺失或损坏时同样按默认处理。
- `pinedrop status` 会显示 MCP 服务是否开启以及策略文件的位置（`--json` 输出中的 `mcp` 字段）。
- 其它 CLI 子命令（`send-text`、`send-file` 等）**不**受此策略限制，它们是给本机使用者直接运行的，策略只约束通过 MCP 接入的 Agent。
- 这是给 Agent 的约定式限制，不是安全边界：同一台机器上的其它进程仍可直接运行 CLI 或改写策略文件。
