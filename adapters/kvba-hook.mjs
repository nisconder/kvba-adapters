// Shared runtime for the zero-build Node adapters. CLI wrappers keep advisory failures at exit 0.
import { readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { setTimeout as delay } from "node:timers/promises";

const string = value => typeof value === "string" ? value : "";
const array = value => Array.isArray(value) ? value : [];
const aliases = { MultiEdit: "edit", NotebookEdit: "edit" };
const tools = {
  claude: { ...aliases, SlashCommand: "slash" },
  trae: { ...aliases, RunCommand: "bash", SearchReplace: "edit", DeleteFile: "edit" },
};
const emitters = { claude: "claude-code-hook", trae: "trae-hook", codex: "codex-notify" };

// FNV-1a on UTF-16 code units, compatible with the original event ids.
function fingerprint(text) {
  let h = 0xcbf29ce484222325n;
  for (let i = 0; i < text.length; i++)
    h = BigInt.asUintN(64, (h ^ BigInt(text.charCodeAt(i))) * 0x100000001b3n);
  return h.toString(16).padStart(16, "0");
}

function files(input, edits) {
  const single = (obj, keys) => keys.map(k => string(obj?.[k])).filter(Boolean);
  const all = [
    ...single(input, ["file_path", "filePath", "path", "notebook_path"]),
    ...array(input.file_paths), ...array(input.filePaths),
    ...edits.flatMap(e => single(e, ["file_path", "filePath"])),
  ];
  return [...new Set(all.filter(s => typeof s === "string"))];
}

export function normalize(agent, h, ts = Date.now()) {
  if (!h || !Object.hasOwn(emitters, agent)) return null;
  const trae = agent === "trae", codex = agent === "codex";
  const projectPath = h.cwd || (trae ? array(h.workspace_roots)[0] || process.env.TRAE_PROJECT_DIR
    : (!codex && process.env.CLAUDE_PROJECT_DIR) || process.cwd());
  if (!projectPath) return null;
  const sessionId = codex ? String(h["thread-id"] || h.thread_id || "") : h.session_id || "";
  const base = {schema:"kvba.event.v1", emitter:emitters[agent], ts, projectPath, sessionId};
  const event = (seed, eventType, intent, text = "", toolName = "", extra = {}) => ({
    ...base, id:fingerprint(seed), eventType, toolName,
    excerpt: {files:[], diffHead:text.slice(0,6000), intent, lineDelta:0,
      hasErrorPath:false, hasApiCall:false, todoOrFixme:false, ...extra},
  });
  const flags = (text, response = "") => ({
    hasErrorPath: /panic!|throw/i.test(text) || (!trae && /unwrap\(\)/i.test(text))
      || /error|failed|exception|panic/i.test(response),
    hasApiCall: /http|curl|fetch\(|axios|npm |pip |go get|bun add/i.test(text),
    todoOrFixme: /todo|fixme/i.test(text),
  });

  if (codex) {
    if (h.type !== "agent-turn-complete") return null;
    const answer = String(h["last-assistant-message"] || "").trim();
    const context = answer || String(array(h["input-messages"]).at(-1) || "").trim();
    const turn = h["turn-id"] || h.turn_id || "";
    return event(`te|${sessionId}|${turn}|${ts}|${context.slice(0,40)}`, "turn.ended",
      answer ? "Codex 收尾:" + answer.slice(0,200) : "Codex 回合结束", context, "", flags(context));
  }
  const name = h.hook_event_name;
  if (!trae && name === "PostToolUseFailure") {
    // Only Claude's shell header is structured. Never forward the error body.
    const command = string(h.tool_input?.command).trim();
    const code = Number(/^Exit code (-?[1-9]\d{0,9})(?:\r?\n|$)/.exec(string(h.error))?.[1]);
    if (!["Bash","PowerShell"].includes(h.tool_name) || h.is_interrupt !== undefined && h.is_interrupt !== false
        || !command || h.tool_input.run_in_background || (code | 0) !== code) return null;
    return normalize(agent, {...h, hook_event_name:"PostToolUse", tool_input:{command}, tool_response:{exit_code:code}}, ts);
  }
  if (trae && name === "Stop")
    return event(`te|${ts}|${String(h.last_assistant_message || "").slice(0,40)}`, "turn.ended", "本轮处理结束");
  if (!trae && name === "PostToolUse" && h.is_interrupt === true) return null;
  if (name !== "PostToolUse") {
    if (trae) return null;
    if (name === "UserPromptSubmit") {
      const text = string(h.prompt);
      return event(`up|${ts}|${text.slice(0,40)}`, "message.updated",
        "用户提示:" + text.slice(0,200), text, "prompt", flags(text));
    }
    if (name === "SessionEnd") {
      const reason = string(h.reason) || "other";
      return event(`se|${sessionId}|${reason}`, "session.ended", `会话结束(${reason})`);
    }
    if (name !== "Stop" && name !== "SubagentStop") return null;
    const active = h.stop_hook_active === true;
    const intent = name === "SubagentStop" ? "子代理回合结束" : active ? "回合结束(停止钩子应答)" : "回合结束";
    return event(`te|${ts}|${name}|${+active}`, "turn.ended", intent);
  }

  const raw = trae ? String(h.tool_name || h.llm_tool_name || "") : string(h.tool_name);
  const tool = Object.hasOwn(tools[agent], raw) ? tools[agent][raw] : raw.toLowerCase();
  if (!trae && tool === "task") return null;
  // Trae takes the first provided value, Claude the longest.
  const pick = (obj, ...keys) => keys.map(k => string(obj?.[k]))
    .reduce((a,b) => !a || (!trae && b.length > a.length) ? b : a, "");
  const input = h.tool_input || {}, edits = trae ? [] : array(input.edits);
  const paths = files(input, edits);
  const command = pick(input, "command", "cmd");
  const intent = command ? "$ " + command : paths[0] ? "编辑 " + paths[0] : "执行 " + raw;
  const response = typeof h.tool_response === "string" ? h.tool_response : JSON.stringify(h.tool_response ?? "");
  const replacements = ["new_string", "newString", "replacement"];
  const diff = trae ? (command ? "" : pick(input, "content", "new_str", "new_string", "replacement"))
    : pick(input, "diff", "patch", "content", ...replacements)
      || edits.map(e => pick(e, ...replacements)).join("\n") || pick(h.tool_response, "diff", "patch");
  const exitCode = h.tool_response?.exit_code ?? h.tool_response?.exitCode;
  const shell = tool === "bash" || (!trae && tool === "powershell");
  const finished = shell && command.trim() && !input.run_in_background && !h.tool_response?.interrupted && !h.is_interrupt;
  const result = finished && (exitCode | 0) === exitCode ? {exitCode} : {};
  return event(`tc|${tool}|${ts}|${intent.slice(0,40)}`, "tool.completed", intent.slice(0,500), diff || response, tool,
    {files:paths, ...result, ...flags(intent + " " + diff, response), lineDelta:!diff || shell ? 0 : diff.split("\n").length});
}

export async function post(ep, payload) {
  const port = Number(ep.port);
  if (!Number.isInteger(port) || port < 1 || port > 65535) return false;
  const send = (path, token, body) => fetch(`http://127.0.0.1:${port}/kvba/${path}`, {
    method:"POST", redirect:"error", signal:AbortSignal.timeout(1800), body,
    headers: {"X-KVBA-Token":token, ...(body && {"Content-Type":"application/json"})},
  }).catch(() => null);
  const hello = await send("hello", ep.helloToken);
  const auth = hello?.ok && await hello.json().catch(() => null);
  for (const backoff of [0,150,300]) {
    if (backoff) await delay(backoff);
    if ((await send("events", auth?.token || ep.eventToken, JSON.stringify(payload)))?.ok) return true;
  }
  return false;
}

export async function run(agent) {
  const debug = text => { if (process.env.KVBA_HOOK_DEBUG) console.error(`[kvba-hook] ${agent} ${text}`); };
  const arg = agent === "codex" && process.argv[2]?.trim();
  let raw, hook, ep;
  try { raw = arg || readFileSync(0, "utf8"); }
  catch { return debug("skip/no-stdin"); }
  if (!raw && agent === "codex") return debug("skip/no-payload");
  try { hook = JSON.parse(raw); } catch { return debug("skip/bad-json"); }
  const ev = normalize(agent, hook);
  const name = agent === "codex" ? hook?.type : hook?.hook_event_name;
  if (!ev) return debug(`skip/unrecognized(${agent === "codex" ? "type" : "event"}=${name ?? "?"})`);
  debug("normalized " + JSON.stringify(ev));
  const {KVBA_ENDPOINT, APPDATA, HOME} = process.env;
  const endpoint = KVBA_ENDPOINT ?? (APPDATA ? APPDATA + "\\dev.kvba.app\\endpoint.json" : HOME + "/.local/share/dev.kvba.app/endpoint.json");
  try { ep = JSON.parse(readFileSync(endpoint, "utf8")); } catch { /* app not running */ }
  if (!ep) return debug("skip/no-endpoint(KVBA 未运行或 endpoint.json 不对)");
  debug(name + " → " + (await post(ep, ev) ? "ok" : "fail/post"));
}

// Export a self-contained copy without overwriting a user's installed hook.
if (process.argv[2] === "--standalone" && pathToFileURL(process.argv[1]).href === import.meta.url) {
  const [, , , agent, file] = process.argv;
  if (!Object.hasOwn(emitters, agent) || !file?.endsWith(".mjs")) throw Error("Expected claude|trae|codex and target.mjs");
  const source = readFileSync(new URL(import.meta.url), "utf8").split("// Export a self-contained")[0];
  writeFileSync(file, source + `await run("${agent}").catch(() => {});\nprocess.exit(0);\n`, {flag:"wx"});
}
