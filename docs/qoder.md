# Qoder 接入 KVBA

在适配器仓库根目录执行下列命令。若已经配置桌面仓库里的旧钩子，请先备份设置，将原命令的脚本路径替换成新路径，避免重复上报。

把 [hooks.sample.json](../adapters/qoder-hook/hooks.sample.json) 的 `hooks` 合入 Qoder 设置文件，并把命令里的占位路径换成 `kvba-qoder-hook.mjs` 的绝对路径。标准构建读取 `~/.qoder/settings.json`；本机 Qoder CN 构建的设置文件是 `%USERPROFILE%\.qoder-cn\settings.json`（以实际构建加载的为准）。改完必须重启 IDE，Qoder 暂不支持 hooks 热加载。

也可以运行安装脚本，它会自动选择当前构建的设置文件、先备份、只追加缺失的事件：

```powershell
node adapters\qoder-hook\install-settings.mjs --dry-run   # 先看将改什么
node adapters\qoder-hook\install-settings.mjs
```

脚本不会打印设置内容（文件里有凭据），重复执行不会重复追加。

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
