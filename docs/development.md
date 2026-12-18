# Agent 适配器开发与验证

[回到使用说明](../README.md)

## 导出单文件

如需单个可复制的脚本，从仓库根目录运行以下命令。其他入口可把 `claude` 替换为 `trae` 或 `codex`，并指定新文件名。目标文件不能已存在。

```powershell
node adapters/kvba-hook.mjs --standalone claude ./kvba-claude-hook.mjs
```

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

- [shared/agent.rs](../shared/agent.rs) 随仓库提供，源文件由 `Keep-Vibe-Brot-Away` 维护。涉及端点字段或 JSONL 读取时，先改桌面端，再同步这里的副本。
- [opencode 插件](../adapters/opencode-plugin/kvba-plugin.ts) 由本仓库维护。本地 [.opencode 入口](../.opencode/plugins/kvba-plugin.ts) 直接导出该插件。桌面端如需该插件，按[安装说明](installation.md#opencode)复制独立文件即可。
- 两仓并排放置时，从桌面仓库执行 `node tests/check-adapters.cjs`，也可传入适配器仓库路径。同步变更时分别提交两边并记录配套版本。
- 原始日志、端点凭证和本机配置不要放进 Git。
