# KVBA Agent 适配器

为本机 KVBA 桌面端上报 Agent 事件。各入口只访问本机回环地址。开发和测试不需要桌面源码、运行中的桌面程序或真实 Agent 配置。

| 入口 | 用途 |
| --- | --- |
| [Claude Code 钩子](adapters/claude-code-hook/hooks.sample.json) | Node 直接运行，包含明确的命令失败事件 |
| [Claude Code 原生适配器](adapters/claude-code/) | Rust bridge 和只读 JSONL watcher |
| [opencode 插件](adapters/opencode-plugin/kvba-plugin.ts) | 可直接复制的独立 TypeScript 文件 |
| [Trae 钩子](adapters/trae-hook/hooks.sample.json) | PostToolUse 与 Stop |
| [Codex 旧版 notify](adapters/codex-notify/config.sample.toml) | 只提供回合结束通知。实时活动检测在桌面端启用 |

安装和故障排查见[接入指南](docs/installation.md)。原来直接引用桌面仓库中脚本的配置，应把路径前缀改到本仓库。原有 `adapters/...` 相对结构保持不变。请保留 [共用 Node 文件](adapters/kvba-hook.mjs)，也可使用以下命令导出单文件。

```powershell
node adapters/kvba-hook.mjs --standalone claude ./kvba-claude-hook.mjs
```

输出路径必须尚不存在。其他入口可选 `trae` 或 `codex`。

## 开发与验证

Node 22 和当前稳定版 Rust。Node 运行时钩子只用内置模块。npm 开发依赖仅供类型检查和测试。从本仓库根目录执行以下命令。

```powershell
npm ci --ignore-scripts
npm run check
npm test
node --check adapters/trae-hook/kvba-trae-hook.mjs
Get-Content adapters/trae-hook/hooks.sample.json -Raw | ConvertFrom-Json | Out-Null

Push-Location adapters/claude-code
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --locked --bins
Pop-Location
npm run test:http
```

回环集成测试启动临时端点并使用虚构目录，核对握手、重试、失败证据和 watcher。测试发布版时使用 `cargo build --locked --bins --release`，随后设 `$env:KVBA_ADAPTER_PROFILE = "release"`。CI 单独检查 Node 钩子及插件，并在 Windows、Ubuntu、macOS 上检查原生适配器和回环集成。

## 与桌面端协作

- [shared/agent.rs](shared/agent.rs) 随仓库提供，源文件由 `Keep-Vibe-Brot-Away` 维护。涉及端点字段或 JSONL 读取时，先改桌面端，再同步这里的副本。
- [opencode 插件](adapters/opencode-plugin/kvba-plugin.ts) 由本仓库维护。本地 [.opencode 入口](.opencode/plugins/kvba-plugin.ts) 直接导出该插件。桌面仓库的同名入口使用已安装的独立副本。
- 两仓并排放置时，从桌面仓库执行 `node tests/check-adapters.cjs`，也可传入适配器仓库路径。同步变更时分别提交两边并记录配套版本。
- 原始日志、端点凭证和本机配置不要放进 Git。
