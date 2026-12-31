# Agent 适配器开发与验证

[回到使用说明](../README.md)

## 导出单文件

如需单个可复制的脚本，从仓库根目录运行以下命令。其他入口可把 `claude` 替换为 `trae` 或 `codex`，并指定新文件名。这里的 `codex` 仅导出[旧版通知脚本](installation.md#旧版-notify)。目标文件不能已存在。

```powershell
node adapters/kvba-hook.mjs --standalone claude ./kvba-claude-hook.mjs
```

## 开发与验证

Node 22 和当前稳定版 Rust。Node 运行时钩子只用内置模块。npm 开发依赖仅供类型检查和测试。从本仓库根目录执行以下命令。

```powershell
npm ci --ignore-scripts
npm run lint
npm run check
npm test
node --check adapters/qoder-hook/install-settings.mjs
Get-Content adapters/qoder-hook/hooks.sample.json -Raw | ConvertFrom-Json | Out-Null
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

`npm run lint` 使用已锁定的 TypeScript 解析器，检查 `adapters/kvba-hook.mjs`、`adapters/*/kvba-*-hook.mjs` 和 opencode 插件正本。运行时的 ESM 导入和转导出只允许 Node 内置模块，各钩子入口还可引用 `../kvba-hook.mjs`。独立插件可使用纯类型导入。动态 `import()` 需要可核对的字面量路径。检查不执行钩子，也不追踪 `require` 或间接加载。新增其他布局的入口时，同步调整检查范围和测试。

回环集成测试启动临时端点并使用虚构目录，核对握手、重试、失败证据和 watcher。测试发布版时使用 `cargo build --locked --bins --release`，随后设 `$env:KVBA_ADAPTER_PROFILE = "release"`。CI 单独检查 Node 钩子及插件，并在 Windows、Ubuntu、macOS 上检查原生适配器和回环集成。

## Codex 本地适配器

[kvba-codex-local](../adapters/codex-local/) 是独立的 Rust 2024 库。初版为 `0.1.0`，使用自己的 `Cargo.lock`，不依赖 Tauri，也不发布到 crates.io。它在桌面端提供的会话目录里发现并增量读取 `rollout-*.jsonl`，汇总活动状态，将已连接项目的回合边界转换为 `kvba.event.v1` 事件。兼容入口 [codex-notify](../adapters/codex-notify/) 单独维护。

桌面端负责仓库路径校验、连接授权、启动和停止观察、接收事件、更新项目记录与简报。安卓端读取简报。调整会话文件格式、偏移恢复、隐私过滤或事件字段时，先在此库用虚构会话补测试，核对跨目录会话只贡献已授权的状态信息，事件不携带提示词、回复或工具参数。

从适配器仓库根目录运行以下检查。CI 在 Windows、Ubuntu 和 macOS 各自独立运行这三步，无需检出桌面仓库。

```powershell
Push-Location adapters/codex-local
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
Pop-Location
```

例如，[桌面提交 21adc05 的来源清单](https://github.com/InfiniteScope/Keep-Vibe-Brot-Away/blob/21adc0555f614031c0aef689d6cd1b97d272d9a8/src-tauri/vendor/kvba-codex-local/source.json)对应[本仓库的 f504dbc](https://github.com/nisconder/kvba-adapters/tree/f504dbca1d5bc5a357aca9dbff14b78ffbab57ae/adapters/codex-local)。核对现有版本时，用清单中的 `revision` 和文件校验值。只更新本仓库不会改变已安装的桌面程序。

桌面端将经过核对的版本和源码固定在 `src-tauri/vendor/kvba-codex-local/`，记录来源提交和文件校验值。更新时，先在适配器仓库提交已通过验证的库，再从并排放置的桌面仓库根目录执行以下命令。同步前核对 `$revision` 确实是准备采用的提交。

```powershell
$revision = git -C ../kvba-adapters rev-parse HEAD
node tools/vendor-codex-local.mjs --sync ../kvba-adapters $revision
# 如果库版本有变化，先更新桌面端的精确依赖版本与锁文件，再继续检查。
node tools/vendor-codex-local.mjs --check ../kvba-adapters
node tools/vendor-codex-local.mjs --check
node tests/check-adapters.cjs ../kvba-adapters
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib codex::tests::
```

核对差异后，在桌面仓库单独提交，保留两边的对应版本。普通构建和不带路径的 `--check` 只使用桌面仓库内的适配器副本，无需拉取适配器提交。其他依赖已缓存时，Cargo 也可加 `--offline` 运行。

## 与桌面端协作

- 桌面端维护 [shared/agent.rs](../shared/agent.rs) 中的端点格式 `EndpointInfo` 和通用宏。修改这些内容时，先改桌面端，再同步这里的副本。
- Claude Code watcher 的 [JSONL 增量读取器](../adapters/claude-code/src/reader.rs) 由本仓库维护，保留 `kvba_adapters::Position` 接口。Codex 会话格式和读取逻辑在上面的独立库中维护。
- [opencode 插件](../adapters/opencode-plugin/kvba-plugin.ts) 由本仓库维护。本地 [.opencode 入口](../.opencode/plugins/kvba-plugin.ts) 直接导出该插件。桌面端如需该插件，按[安装说明](installation.md#opencode)复制独立文件即可。
- 两仓并排放置时，从桌面仓库执行 `node tests/check-adapters.cjs`，也可传入适配器仓库路径。同步变更时分别提交两边并记录配套版本。
- 原始日志、端点凭证和本机配置不要放进 Git。
