# 连接编程助手

> 状态：Current ｜ 受众：使用者与维护者 ｜ 权威范围：适配器安装、验证、故障排查与能力边界 ｜ 最近核对：2026-12-19

使用 [Codex 本地检测](#codex)时，直接在桌面端连接项目。使用外部脚本时，从 `kvba-adapters` 仓库根目录执行下列命令。给其他项目安装时，按目标目录修改示例中的路径。

## 共用机制

KVBA 启动后会在应用数据目录写入 `endpoint.json`。外部适配器读取其中的随机端口和鉴权信息，通过本机回环地址调用 `/kvba/hello` 与 `/kvba/events`。内置的 [Codex 本地接入](#codex) 在进程内写入事件，不需要配置这个端点。

适配器的设计原则是“失败不阻塞 Agent”：网络错误会重试并最终丢弃本次上报。是否接入成功，应以 KVBA 设置面板“运行状态 → 事件链路”的计数增长为准，不能只看 Agent 侧是否报错。

Windows 默认端点文件为：

```text
%APPDATA%\dev.kvba.app\endpoint.json
```

Claude Code 的 Rust bridge 和 watcher 用 `KVBA_DATA_DIR` 指定端点所在目录。Node 钩子和 opencode 插件用 `KVBA_ENDPOINT` 指定 `endpoint.json` 的完整文件路径。设置前先核对 KVBA 主程序实际使用的数据目录，尤其是在 macOS 上。

## 能力矩阵

三个 Node 入口共用 `adapters/kvba-hook.mjs`。直接指向仓库中的脚本即可。若只复制一个文件，请先导出独立版本，输出路径必须尚不存在。例如运行 `node adapters/kvba-hook.mjs --standalone claude ./kvba-claude-hook.mjs`，另可将 `claude` 换成 `trae` 或 `codex` 并指定对应文件名。

工具结果中明确给出的整数退出码可以作为单条测试命令的证据。Node 钩子读取 `tool_response.exit_code` 或 `exitCode`，opencode 读取 `metadata.exit`、`exitCode` 或 `exit_code`。字段缺失时保留未知，不从输出文字推断失败。具体能否拿到结果取决于宿主和钩子。

| 适配器 | 工具事件 | 回合边界 | 自动形成 `WorkUnit` | 主要限制 |
|---|---:|---:|---:|---|
| opencode 插件 | 是 | 是 | 是 | 无统一测试退出状态 |
| Claude Code Node 钩子 | 是 | 是 | 是 | 启用了命令失败事件，异步上报可能乱序 |
| Claude Code Rust bridge | 是 | 是 | 是 | 需要编译，样例同样接收命令失败，使用 Stop 收口 |
| Claude Code JSONL watcher | 是 | 否 | 否 | 暂走旧门控兼容路径 |
| Trae 钩子 | 是 | 是 | 是 | 工具响应文本不等同可靠退出状态 |
| [Qoder 钩子](qoder.md) | 是 | 是 | 是 | 需要从本机转录中唯一匹配调用与结果，才能确认退出码 |
| Codex 本地接入 | 否 | 是 | 是 | 单仓库摄入，其他主会话可选显示状态和文件夹名 |
| Codex `notify` | 否 | 是 | 是 | 仅能结合回合结束时 Git 快照，无法提供逐工具证据 |

“自动形成 `WorkUnit`”只表示能够收口回合。多条命令串联、命令截断、缺少退出码或结果无法归属到单条检查时，测试状态保留 `Unknown`。

## opencode

插件正本位于 `adapters/opencode-plugin/kvba-plugin.ts`，本仓库的 `.opencode/plugins/kvba-plugin.ts` 直接导出正本中的插件。CI 会核对两个入口的导出。复制到其他地方时只需插件正本。

全局安装：

```powershell
New-Item -ItemType Directory -Force "$env:USERPROFILE\.config\opencode\plugins"
Copy-Item adapters\opencode-plugin\kvba-plugin.ts "$env:USERPROFILE\.config\opencode\plugins\kvba-plugin.ts"
```

单项目安装：

```powershell
$target = 'C:\work\your-project\.opencode\plugins'
New-Item -ItemType Directory -Force -Path $target
Copy-Item -LiteralPath adapters\opencode-plugin\kvba-plugin.ts -Destination $target -Confirm
```

重启 opencode 会话后执行一次工具调用，并确认 KVBA 的事件计数增加。插件会串行发送工具事件和 `turn.ended`，避免边界先于最后一个工具结果到达。

## Claude Code

### Node 钩子（推荐）

把 [hooks.sample.json](../adapters/claude-code-hook/hooks.sample.json) 中的 `hooks` 合入以下任一配置：

- 全局：`%USERPROFILE%\.claude\settings.json`。
- 单项目：`<项目>\.claude\settings.json`。

示例使用 `$CLAUDE_PROJECT_DIR/adapters/claude-code-hook/kvba-claude-hook.mjs`。脚本不在当前项目内时，改为脚本的绝对路径。Claude Code 通过 shell 执行命令，路径包含空格时应保留示例中的引号。

合并配置后请新开会话验证。Node 示例使用 `UserPromptSubmit`、`PostToolUse`、`PostToolUseFailure`、`Stop`、`SubagentStop` 和 `SessionEnd`。各个事件异步上报，工具完成事件可能比回合边界更晚到达。

升级旧配置时，两种桥都要单独合并 [PostToolUseFailure](https://code.claude.com/docs/en/hooks#posttoolusefailure-input)。只有 Bash 或 PowerShell 在错误首行明确给出非零 `Exit code N` 时才上报失败，错误正文不进入这一事件。中断、后台启动、权限拒绝、进程未启动都不据此判为失败。缺少明确的退出码 0 时也不会确认复查通过。

手工验证脚本：

```powershell
$env:KVBA_HOOK_DEBUG = "1"
'{"hook_event_name":"Stop","session_id":"manual-test","cwd":"C:\\project"}' |
  node adapters\claude-code-hook\kvba-claude-hook.mjs
```

看到 `→ ok` 表示端点可达；`fail/post` 或 `skip/no-endpoint` 时先检查 KVBA 是否运行以及 `endpoint.json` 是否属于当前进程。

### Rust bridge（可选）

```powershell
Push-Location adapters\claude-code
cargo build --locked --release
Pop-Location
```

构建产物为 `kvba-claude-bridge` 与 `kvba-claude-watcher`。把 [hooks.settings-sample.json](../adapters/claude-code/hooks.settings-sample.json) 中的命令改为 bridge 的绝对路径，再合入 Claude Code 配置。

Rust 样例只订阅 `PostToolUse`、`PostToolUseFailure` 与 `Stop`。用于失败事件的命令和普通工具事件相同，两处路径都要替换。编译使用本仓库中的 [shared/agent.rs](../shared/agent.rs)。同步规则见[开发说明](development.md#与桌面端协作)。

JSONL watcher 只作为兜底。它没有稳定的回合边界，因此不能进入 `WorkUnit` 自动聚合链路。bridge 与 watcher 同开时，服务端会在 5 秒窗口内按内容指纹判重；边缘字段不同仍可能形成两条事件。

## Codex

### 本地检测

1. 在 KVBA「设置 → Codex 本地接入」粘贴当前 Git 仓库根目录的绝对路径，点「连接」。找不到入口时，先更新到[支持本地接入的桌面版本](https://github.com/InfiniteScope/Keep-Vibe-Brot-Away/tree/21adc0555f614031c0aef689d6cd1b97d272d9a8)。
2. 回到桌面圆点，点「接手」核对选中的项目和版本。首次连接即可查看[已有项目依据](https://github.com/InfiniteScope/Keep-Vibe-Brot-Away/blob/21adc0555f614031c0aef689d6cd1b97d272d9a8/docs/briefings.md#在本机接手项目)。
3. 在 Codex 桌面端或 CLI 中，以这个根目录为工作目录开始一轮工作。点 KVBA 桌面圆点查看会话状态。回合结束后，桌面端会检查该项目是否有可展示的变化。
4. 需要查看其他目录的主会话时，勾选「显示其他目录的主会话状态」。如需辨认项目，再勾选「显示这些项目的文件夹名」。其他目录的活动不会生成项目记录。

本地检测随 KVBA 一起安装。它在本机读取会话标识、工作目录、时间和回合状态，跳过对话正文和工具参数。无需联网、另装 Rust 库、配置 `notify` 或提供模型密钥。回合结束只表示这轮工作已结束，不能证明测试通过。

### 旧版 notify

启用本地检测时，KVBA 会忽略旧 Codex 适配器经 HTTP 上报的事件，避免重复收口和跨目录入库。已有其他程序使用 `notify` 时，请保留它并使用本地检测。

只需收尾通知、且尚未配置 `notify` 时，可以把以下设置放在 `%USERPROFILE%\.codex\config.toml` 的顶层，换成脚本实际绝对路径。该旧脚本会采集收尾文本或最后一条输入作为摘要，数据范围比本地检测更广。

```toml
notify = ["node", "C:\\Users\\me\\kvba-adapters\\adapters\\codex-notify\\kvba-codex-hook.mjs"]
```

重启 Codex 会话后完成一次任务，再确认 KVBA 的事件计数增加。若没有事件，依次检查：

1. `notify` 是否位于 TOML 顶层，而不是某个 `[section]` 下。
2. `node` 是否在 Codex 进程的 `PATH` 中；GUI 启动时可改用 Node.js 绝对路径。
3. 脚本路径是否为绝对路径。参数由 Codex 直接传给进程，不经过 shell，不要加入 `~`、`$HOME` 或重定向语法。

手工验证：

```powershell
$env:KVBA_HOOK_DEBUG = "1"
node adapters\codex-notify\kvba-codex-hook.mjs '{"type":"agent-turn-complete","thread-id":"t1","turn-id":"1","cwd":"C:\\project","last-assistant-message":"完成修改"}'
```

[Codex 的 `notify` 配置](https://learn.chatgpt.com/docs/config-file/config-advanced) 当前只发出 `agent-turn-complete`。该脚本仅能在回合完成后触发 Git 快照，无法提供实时活动、逐工具操作、测试退出状态或审批等待。

## Trae

复制示例配置：

```powershell
$target = 'C:\work\your-project\.trae'
New-Item -ItemType Directory -Force -Path $target
if (Test-Path "$target/hooks.json") { throw '请合并现有 hooks.json' }
Copy-Item -LiteralPath adapters\trae-hook\hooks.sample.json -Destination "$target/hooks.json"
```

编辑目标项目的 `.trae/hooks.json`，把占位符换成脚本的绝对路径。随后：

1. 在 Trae 的“设置 → Hooks”中确认项目钩子已启用。
2. 新开一个会话；Trae 只在创建会话时读取钩子配置。
3. 确认命令路径不含空格。当前 Trae 沙箱对带空格路径的引号处理不稳定；可将脚本放到无空格目录，或在 Windows 使用 8.3 短路径且不要添加内层引号。

查找 Windows 短路径：

```powershell
(New-Object -ComObject Scripting.FileSystemObject).GetFolder("C:\path with spaces\KVBA").ShortPath
```

手工验证：

```powershell
$env:KVBA_HOOK_DEBUG = "1"
'{"hook_event_name":"Stop","session_id":"manual-test","cwd":"C:\\project"}' |
  node adapters\trae-hook\kvba-trae-hook.mjs
```

## 共用故障排查

Claude Code、Trae 和旧版 Codex 的 Node 钩子启用 `KVBA_HOOK_DEBUG=1` 后，只在标准错误中记录适配器名、归一化事件类型和处理状态。命令、路径、会话标识和工具输出仍按原规则发送给本机 KVBA，不再写入调试日志。

| 症状 | 检查 | 修复 |
|---|---|---|
| 事件计数一直为 0 | `endpoint.json` 是否存在、端口是否属于当前 KVBA 进程 | 重启 KVBA，再重启 Agent 会话 |
| 手工脚本显示 `skip/no-endpoint` | 适配器读取的数据目录是否正确 | 清除错误的 `KVBA_DATA_DIR`，或指向主程序真实数据目录 |
| 脚本显示 `fail/post` | KVBA 是否仍在运行、端口是否已随机化 | 重启 KVBA 后重新执行手工验证 |
| Claude Code 没有新事件 | 配置是否已加载到新会话、脚本路径引号是否正确 | 新开会话；路径含空格时保留引号 |
| Trae 显示启用但没执行 | 命令路径是否含空格、是否仍在旧会话 | 使用无空格/短路径并新开会话 |
| Codex 始终显示等待 | 工作目录是否完全匹配，KVBA 能否访问同一份本机会话目录 | 在设置中连接实际仓库根目录，核对 `CODEX_HOME` |
| Codex 的旧版通知脚本无事件 | `notify` 是否处于 TOML 顶层、Node.js 是否可见 | 保留其他程序已有的通知配置，可改用内置检测 |

Windows 运行日志位于 `%LOCALAPPDATA%\dev.kvba.app\logs\KVBA.log`。适配器不向 Agent 显示错误时，以手工验证输出和该日志共同判断。
