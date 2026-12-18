# 把编程助手接入 KVBA

想让 [KVBA 桌面端](https://github.com/InfiniteScope/Keep-Vibe-Brot-Away) 知道刚才改了哪些文件、运行了什么检查，或者一轮工作什么时候结束？先启动桌面端，再按你使用的工具选一个入口。

## 选我的工具

| 正在用 | 怎么接入 |
| --- | --- |
| Codex 桌面端或 CLI | 打开 KVBA「设置 → Codex 本地接入」，连接项目的 Git 根目录。没有这个入口时，请使用[支持本地接入的桌面版本](https://github.com/InfiniteScope/Keep-Vibe-Brot-Away/tree/26701b5aff30b4b7ddbb5e68d641b9895825659b)。只需要回合结束通知时才用 [旧版 notify](docs/installation.md#codex) |
| Claude Code | 推荐 [Node 钩子](docs/installation.md#node-钩子推荐)。要捕捉明确的检查失败，记得同时合入成功和失败事件。也有 [Rust 版本](docs/installation.md#rust-bridge可选) |
| opencode | 只需复制[独立插件](adapters/opencode-plugin/kvba-plugin.ts)，按[安装说明](docs/installation.md#opencode)选择全局或单项目使用 |
| Trae | 按[兼容钩子说明](docs/installation.md#trae)合并配置，脚本路径请避开空格 |
| Qoder | [桌面仓库](https://github.com/InfiniteScope/Keep-Vibe-Brot-Away/tree/main/adapters/qoder-hook)保留了 Qoder 的配置和安装工具 |

## 第一次接入

使用 Codex 内置接入时，按[连接项目的步骤](https://github.com/InfiniteScope/Keep-Vibe-Brot-Away/blob/26701b5aff30b4b7ddbb5e68d641b9895825659b/docs/adapters.md#codex)操作即可。下面三步适用于需要外部脚本的工具。

1. [下载适配器压缩包](https://github.com/nisconder/kvba-adapters/archive/refs/heads/main.zip)，解压到一个以后不会移动的文件夹。Node 钩子需要本机有 Node.js，推荐 22 版。
2. 按上表打开对应说明。将示例合并到已有设置，换成实际的脚本绝对路径。直接用 Node 入口时，请保留整个 `adapters` 目录，几个脚本会共用其中的 `kvba-hook.mjs`。
3. 重启编程助手或新开会话，完成一次操作。回到 KVBA「设置 → 运行状态 → 事件链路」，看接收条数是否增加。使用 Codex 内置检测时，可以直接看桌面圆点中的会话状态。

已经在用旧版脚本？如果配置指向原桌面项目中的 `adapters/...`，将前面的目录换成这次解压的位置。已经单独复制的 opencode 插件可继续使用。

## 为什么没有显示结果

- **事件数没变化**，先确认 KVBA 正在运行，脚本路径仍然有效。更多情况见[故障排查](docs/installation.md#共用故障排查)。
- **有事件，没有卡片**，等待当前回合结束。没有可核实的新变化时可能不会生成新卡片。
- **结果显示未知**，说明缺少可归属的退出码。例如 Codex 本地检测只能看到回合活动，无法判断测试是否通过。

外部钩子把事件发送给这台电脑上的 KVBA。不同工具提供的内容可能包括文件名、命令或片段。不要分享 `endpoint.json` 或含凭证的本机配置。

[完整安装指南](docs/installation.md) · [开发、导出和测试](docs/development.md)
