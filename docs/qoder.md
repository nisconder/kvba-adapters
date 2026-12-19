# Qoder 接入 KVBA

在适配器仓库根目录执行下列命令。若已经配置桌面仓库里的旧钩子，请先备份设置，将原命令的脚本路径替换成新路径，避免重复上报。

把 [hooks.sample.json](../adapters/qoder-hook/hooks.sample.json) 的 `hooks` 合入 Qoder 设置文件，并把命令里的占位路径换成 `kvba-qoder-hook.mjs` 的绝对路径。标准构建读取 `~/.qoder/settings.json`；本机 Qoder CN 构建的设置文件是 `%USERPROFILE%\.qoder-cn\settings.json`（以实际构建加载的为准）。改完必须重启 IDE，Qoder 暂不支持 hooks 热加载。

也可以运行安装脚本。默认先查找 CN 版设置，再查找标准版。两者同时存在时，可用 `--settings <文件路径>` 明确指定实际使用的文件。先预览，确认路径和新增事件后再安装。

```powershell
node adapters\qoder-hook\install-settings.mjs --dry-run   # 先看将改什么
node adapters\qoder-hook\install-settings.mjs
```

脚本只在有新事件要添加时备份并写入，重复执行会跳过已安装的命令。脚本不会打印设置内容或 JSON 报错里的原文。

- 如提示已有旧路径、不同写法或重复命令，请先备份设置，手动核对提示中的事件。只保留一条指向当前脚本的 `node "脚本绝对路径"` 命令，其他工具的命令原样保留。重新执行 `--dry-run` 核对。
- 如设置文件根节点或 `hooks` 不是对象，或下列六个事件的分组格式异常，安装器会停止，保留原文件。按样例核对事件和组内 `hooks` 数组后再试。`--settings` 缺少路径时，安装器会直接退出。

样例订阅 `UserPromptSubmit`、`PostToolUse`、`PostToolUseFailure`、`Stop`、`SubagentStop` 与 `SessionEnd`。工具名会归一化为门控使用的小写名（`Bash` ≡ `run_in_terminal`）。

手工验证可使用下面的虚构事件，无需启动 KVBA。请在单独的 PowerShell 窗口运行，验证后关闭窗口，以免调试变量影响后续会话。

```powershell
$env:KVBA_HOOK_DEBUG = "1"
$env:KVBA_HOOK_DRY_RUN = "1"
'{"hook_event_name":"PostToolUse","session_id":"manual","cwd":"C:\\project","tool_name":"Bash","tool_input":{"command":"cargo test"},"tool_response":"ok","transcript_path":""}' |
  node adapters\qoder-hook\kvba-qoder-hook.mjs
```

`KVBA_HOOK_DEBUG=1` 只向标准错误输出固定的事件类型和处理状态。`KVBA_HOOK_DRY_RUN=1` 会跳过上报，向标准输出写一行完整的归一化事件，其中可能包含项目路径、命令、提示词和工具输出。请只用虚构数据试跑，避免把真实事件粘贴到日志或工单。正常运行时适配器读取 `endpoint.json`，向本机 KVBA 上报。

**Qoder 如何认定一次执行的结果**

IDE 的 `PostToolUse.tool_response` 是文本。钩子只在本机读取 `transcript_path` 指向的会话记录，最多取末尾 512 KiB。提供 `tool_use_id` 时，调用和结果必须能一一对应，还要核对会话、工具、命令和已知执行目录。旧钩子缺少调用编号时，仅使用完整可读记录中能唯一定位的调用。结果中断、信号终止、证据矛盾或无法唯一匹配时，退出码留空，状态为 `Unknown`。

钩子会向本机 KVBA 提交执行编号、命令、已知目录、退出码、输出定位和有限摘录。执行目录缺失时保持空值。即使能确认这次执行失败，也不能用另一个目录的成功来解除提醒。项目根目录仅用于确定项目归属。重复回调依据稳定的调用标识去重，回合结束优先使用轮次或事件编号。完全缺少可靠标识时，不能保证识别出重复的结束通知。
