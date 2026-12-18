// KVBA Claude Code Hook 适配器(零编译版):stdin 收 hook JSON → 归一化 → 上报本地 KVBA。
// 由 ~/.claude/settings.json 的 hooks 在事件触发时以 bash 命令执行;配置见同目录 hooks.sample.json。
// 与 adapters/claude-code 里的 Rust bridge 功能等价,区别是**不需要 cargo build**:
// 装好 Node 就能用,代价是多一个 node 运行时依赖。两者同开会双报,
// 服务端按 emitter 无关的内容指纹在 5s 窗口内判重,但**只选一种接**。
//
// 铁律:任何情况都以 exit 0 结束。exit 2 在 Claude Code 里是**阻断语义**(stderr 会回喂给模型),
// 任何非 0 退出都可能把 hook 的失败变成用户看得见的报错 —— 观察者绝不允许干预主流程。
// A missing shared module must not prevent the agent from completing its turn.
await import("../kvba-hook.mjs").then(m => m.run("claude")).catch(() => {
  if (process.env.KVBA_HOOK_DEBUG) console.error("[kvba-hook] claude skip/runtime");
});
process.exit(0);
