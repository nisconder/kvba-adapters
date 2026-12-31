# KVBA 适配器

- 先读 [开发与验证](docs/development.md)，涉及宿主事件或安装时核对 [接入说明](docs/installation.md)。按实际入口修改，保留原生桥、Node 钩子和插件的能力差异。
- 上报失败不得阻塞宿主。测试只用虚构会话、临时配置或本机模拟端点。不要把真实转录、端点文件或带密钥的配置放进日志和提交。Qoder 安装器遇到格式错误和命令冲突时应报错并保留原文件，见 [Qoder 说明](docs/qoder.md)。
- 测试结果需要能归属到单次调用。缺少可信退出码时保留未知，不从输出文字猜测。Qoder 调整匹配逻辑时补充目录、会话或调用编号冲突的反例。Claude 的失败首行规则只用于对应的失败事件。
- Node 钩子应能在没有 npm 依赖的环境运行。opencode 改 `adapters/opencode-plugin/kvba-plugin.ts` 正本，保留 `.opencode/plugins/` 的转导出。改动后执行 `npm run lint`、`npm run check`、`npm test`。
- Codex 本地观察器只处理元数据，跨目录会话只提供已授权状态，不创建事件。旧 `codex-notify` 另有数据范围。不要手改桌面端固定副本，按开发指南同步。端点契约 `shared/agent.rs` 从桌面仓库同步到这里。
- Rust 改动在对应 crate 下运行 `cargo fmt --all --check`、`cargo clippy --all-targets --locked -- -D warnings` 和 `cargo test --locked`。Claude 原生桥另在该目录执行 `cargo build --locked --bins`，再从根目录运行 `npm run test:http`。报告本机实际验证的平台与未覆盖的集成。
