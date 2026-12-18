// KVBA TraeCode Hook 适配器:从 stdin 读 TraeCode 的 hook JSON → 归一化 → 上报本地 KVBA。
// 由 Trae 的 .trae/hooks.json 在 PostToolUse / Stop 事件触发(Windows 下经 PowerShell 执行 node)。
// 接入配置见同目录 hooks.sample.json;无需编译,装好 Node 即可用。
// 铁律:任何情况都以 exit 0 结束,绝不阻断 Trae 主流程(advisory 观察者)。
// A missing shared module must not prevent the agent from completing its turn.
await import("../kvba-hook.mjs").then(m => m.run("trae")).catch(() => {
  if (process.env.KVBA_HOOK_DEBUG) console.error("[kvba-hook] trae skip/runtime");
});
process.exit(0);
