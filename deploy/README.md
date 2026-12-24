# PineDrop 自建中转服务（可选 / 跨网段使用）

默认情况下，PineDrop 运行在 **`LanOnly`** 纯局域网模式，不需要任何服务器。

如需跨 VLAN、跨分公司或外网远程互传，可用本目录一键部署 **`iroh-relay`**（仅转发端到端加密密文，服务器无法查看消息与文件明文）：

```bash
# 1. 修改 Caddyfile 中的域名（指向你的服务器 IP）
# 2. 放行端口：TCP 80/443 与 UDP 3478
docker compose up -d
```

部署完成后，在 **PineDrop 客户端 → 设置 → 服务器中转**：
- 模式切换为 **`Hybrid`**（局域网直连优先，失败自动走中转）或 **`RelayOnly`**（强制中转）
- 填入 `https://relay.example.com` 并保存，重启客户端生效。
