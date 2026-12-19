// 把 KVBA Qoder 钩子合并进 Qoder 设置文件。
// 用法:
//   node adapters/qoder-hook/install-settings.mjs              # 自动选当前构建的设置文件
//   node adapters/qoder-hook/install-settings.mjs --dry-run    # 只报告将改什么
//   node adapters/qoder-hook/install-settings.mjs --settings <path>
//
// 行为:先备份 → 只在 hooks 下追加缺失的事件 → 校验 JSON → 不打印文件内容。
// 幂等:命令已存在的事件不会重复追加。
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const hookScript = path.join(here, "kvba-qoder-hook.mjs");

function reject(reason) {
  console.error(reason + " 未做任何修改。");
  process.exit(1);
}

function defaultSettings() {
  const home = os.homedir();
  const candidates = [
    path.join(home, ".qoder-cn", "settings.json"),
    path.join(home, ".qoder", "settings.json"),
  ];
  return candidates.find((p) => fs.existsSync(p)) ?? candidates[0];
}

let dryRun = false;
let settingsPath;
for (let i = 2; i < process.argv.length; i++) {
  if (process.argv[i] === "--dry-run") {
    dryRun = true;
  } else if (process.argv[i] === "--settings" && settingsPath === undefined) {
    settingsPath = process.argv[++i];
    if (!settingsPath?.trim() || settingsPath.startsWith("-")) reject("请在 --settings 后指定设置文件路径。");
  } else {
    reject("仅支持 --dry-run 和一次 --settings <路径>。");
  }
}
settingsPath ??= defaultSettings();

if (!fs.existsSync(hookScript)) {
  console.error(`找不到钩子脚本: ${hookScript}`);
  process.exit(1);
}
if (!fs.existsSync(settingsPath)) {
  console.error(`找不到设置文件: ${settingsPath}`);
  console.error("用 --settings <path> 指定当前 Qoder 构建实际加载的设置文件。");
  process.exit(1);
}

let settings;
try {
  settings = JSON.parse(fs.readFileSync(settingsPath, "utf8"));
} catch {
  // JSON.parse errors may include fragments of the user's credentials.
  reject("无法读取设置文件或 JSON 格式有误。");
}

const command = `node "${hookScript}"`;
const handler = { type: "command", command, timeout: 5, async: true };
const events = {
  UserPromptSubmit: {},
  PostToolUse: { matcher: "*" },
  PostToolUseFailure: { matcher: "*" },
  Stop: {},
  SubagentStop: {},
  SessionEnd: {},
};

const isObject = (value) => value !== null && typeof value === "object" && !Array.isArray(value);
if (!isObject(settings)) reject("设置文件的根节点需要是对象。");
if (settings.hooks === undefined) settings.hooks = {};
if (!isObject(settings.hooks)) reject("设置里的 hooks 需要是对象。");

// Treat any other invocation of the same script as a migration conflict.
// Never interpret shell commands or rewrite the user's original handler.
const scriptName = /(?:^|[\s"'\\/])kvba-qoder-hook\.mjs(?=$|[\s"';&|])/i;
const added = [];
const skipped = [];
for (const [event, group] of Object.entries(events)) {
  const list = settings.hooks[event] === undefined ? [] : settings.hooks[event];
  if (!Array.isArray(list) || !list.every(g => isObject(g) && Array.isArray(g.hooks) && g.hooks.every(isObject))) {
    reject("请检查 hooks." + event + " 及其中各组 hooks 的数组格式。");
  }
  const matches = list.flatMap(g => g.hooks).filter(h => typeof h.command === "string" && scriptName.test(h.command));
  if (matches.length > 1 || (matches.length === 1 && matches[0].command !== command)) {
    reject("请先备份设置，手动核对 " + event + " 中的 kvba-qoder-hook.mjs，只保留一条指向本目录的命令。");
  }
  if (matches.length) {
    skipped.push(event);
    continue;
  }
  list.push({ ...group, hooks: [{ ...handler }] });
  settings.hooks[event] = list;
  added.push(event);
}

console.log(`设置文件: ${settingsPath}`);
console.log(`钩子脚本: ${hookScript}`);
console.log(`新增: ${added.length ? added.join(", ") : "无"}`);
console.log(`已存在: ${skipped.length ? skipped.join(", ") : "无"}`);

if (dryRun) {
  console.log("dry-run: 未写入。去掉 --dry-run 执行实际修改。");
  process.exit(0);
}
if (!added.length) {
  console.log("无需修改。");
  process.exit(0);
}

const backup = `${settingsPath}.kvba-backup-${new Date()
  .toISOString()
  .replace(/[:.]/g, "-")}`;
fs.copyFileSync(settingsPath, backup);
fs.writeFileSync(settingsPath, `${JSON.stringify(settings, null, 2)}\n`, "utf8");
try {
  JSON.parse(fs.readFileSync(settingsPath, "utf8"));
} catch {
  console.error(`写入后 JSON 校验失败，请核对备份: ${backup}`);
  process.exit(1);
}
console.log(`已写入。备份: ${backup}`);
console.log("完全退出并重启 Qoder 后生效（不支持热加载）。");
