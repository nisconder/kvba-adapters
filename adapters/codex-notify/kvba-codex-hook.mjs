// KVBA Codex notify 适配器:把 OpenAI Codex CLI 的 notify 事件归一化后上报本地 KVBA。
// 接入:~/.codex/config.toml 里加一行顶层键 notify = ["node", "<本文件绝对路径>"],见同目录 config.sample.toml。
// 无需编译,装好 Node 即可用。
//
// Codex 的 hook 面与 Trae/Claude Code 有三点结构性差异,决定了本脚本的形状:
// 1. **payload 走 argv 而不是 stdin** —— Codex 把 JSON 作为最后一个参数追加到命令上(所以读 process.argv[2])。
//    为保留"不经宿主包装层自证"的排查路径,argv 为空时回退读 stdin。
// 2. notify 只发送 agent-turn-complete。此脚本仅上报 turn.ended，KVBA 可据此收集 Git 快照。
//    要显示进行中的回合，请用 KVBA 设置中的 Codex 本地接入，保留既有 notify。
//    禁止从收尾文本推测改动文件。此脚本与 Codex 的独立 Hooks 机制无关。
// 3. **不经 shell 直接 exec**:没有管道/&&/变量展开,也**不需要**给带空格的路径加引号
//    (Trae 那条坑在这里不存在)。
//
// 铁律:任何情况都以 exit 0 结束,绝不阻断 Codex(notify 本就是 fire-and-forget,stdout/stderr 被丢弃)。
// A missing shared module must not prevent the agent from completing its turn.
await import("../kvba-hook.mjs").then(m => m.run("codex")).catch(() => {
  if (process.env.KVBA_HOOK_DEBUG) console.error("[kvba-hook] codex skip/runtime");
});
process.exit(0);
