// Build the two native binaries with cargo build --bins in adapters/claude-code.
// This test never looks for a running KVBA, agent profile or real project.
const {test} = require("node:test");
const assert = require("node:assert/strict");
const {spawn} = require("node:child_process");
const {mkdtempSync, writeFileSync, unlinkSync, rmdirSync, mkdirSync, existsSync} = require("node:fs");
const {createServer} = require("node:http");
const {once} = require("node:events");
const {join, resolve} = require("node:path");
const {tmpdir} = require("node:os");

const profile = process.env.KVBA_ADAPTER_PROFILE === "release" ? "release" : "debug";
const adapter = resolve(__dirname, "../adapters/claude-code");
const base = join(process.env.CARGO_TARGET_DIR || join(adapter, "target"), profile);
const binary = name => join(base, "kvba-claude-" + name + (process.platform === "win32" ? ".exe" : ""));
const hook = resolve(__dirname, "../adapters/claude-code-hook/kvba-claude-hook.mjs");

test("both bridges carry attributable results through HTTP; watcher input alone stays unverified", {timeout:35000}, async t => {
  for (const name of ["watcher","bridge"]) assert.ok(existsSync(binary(name)), "Build first: " + binary(name));
  const dir = mkdtempSync(join(tmpdir(),"kvba-events-"));
  const endpoint = join(dir, "endpoint.json");
  const projects = join(dir, "projects"), project = join(projects,"dummy"), jsonl = join(project, "fixture.jsonl");
  const env = {...process.env, KVBA_DATA_DIR:dir, KVBA_ENDPOINT:endpoint, KVBA_CLAUDEDIR:dir, KVBA_WATCH_INTERVAL_MS:"60",
    KVBA_HOOK_DEBUG:"", CLAUDE_PROJECT_DIR:project, NO_PROXY:"127.0.0.1"};
  const messages=[], requests=[];
  let retries=0, handshake=true;
  const server = createServer(async (req,res) => {
    const token=req.headers["x-kvba-token"];
    requests.push([req.url, token]);
    let body="";
    for await (const chunk of req) body+=chunk;
    if (req.url==="/kvba/hello" && token==="hello") {
      res.writeHead(handshake ? 200 : 503, {"Content-Type":"application/json"});
      return res.end('{"token":"exchanged"}');
    }
    if (req.url!=="/kvba/events" || token!==(handshake ? "exchanged" : "fallback")) return res.writeHead(403).end();
    if (retries>0) { retries--; return res.writeHead(503).end(); }
    messages.push(JSON.parse(body));
    res.writeHead(200).end("{}");
    server.emit("received");
  });
  t.after(() => {
    server.close();
    server.closeAllConnections();
    for (const path of [jsonl,endpoint]) if(existsSync(path)) unlinkSync(path);
    for (const path of [project,projects,dir]) if(existsSync(path)) rmdirSync(path);
  });
  mkdirSync(projects); mkdirSync(project);
  server.listen(0,"127.0.0.1");
  await once(server,"listening");
  writeFileSync(endpoint,JSON.stringify({port:server.address().port,helloToken:"hello",eventToken:"fallback"}));
  const command="npm run typecheck";
  const input={hook_event_name:"PostToolUse",tool_name:"Bash",session_id:"example",cwd:project,tool_input:{command}};
  for (const [exe,args,emitter] of [[binary("bridge"),[],"claude-code-bridge"],[process.execPath,[hook],"claude-code-hook"]]) {
    const failure={hook_event_name:"PostToolUseFailure", error:"Exit code 7\r\nsecret-marker", is_interrupt:false};
    for(const [response, code, extra={}] of [
      [{exit_code:1},1],[{output:"passed"},undefined],[{exitCode:0},0],
      [{exitCode:0},0,{tool_name:"PowerShell"}],
      [{exit_code:0,interrupted:true},undefined],
      [{exit_code:0},undefined,{tool_input:{command,run_in_background:true}}],
      [undefined,7,{...failure,tool_name:"PowerShell"}],
      [{exit_code:0,diff:"secret-marker"},7,{...failure,tool_input:{command,patch:"secret-marker"}}],
      [undefined,-2,{...failure,error:"Exit code -2"}],
      ...[{error:"Exit code 0"},{error:"Exit code 1 failed"},{error:"process error\nExit code 2"},
          {error:"Exit code 2147483648"},{tool_name:"Edit"},{is_interrupt:true},{tool_input:{command,run_in_background:true}}]
          .map(change=>[{exit_code:7},null,{...failure,...change}])
    ]) {
      handshake=code!==0;
      retries=code===1 ? 2 : 0;
      messages.length=requests.length=0;
      const proc=spawn(exe,args,{env,cwd:dir,windowsHide:true,timeout:7000});
      proc.stdin.end(JSON.stringify({...input, tool_response:response,...extra}));
      assert.equal((await once(proc,"close"))[0],0);
      if (code === null) {
        assert.equal(requests.length,0,JSON.stringify(extra));
        continue;
      }
      assert.equal(requests.length,code===1 ? 4 : 2,JSON.stringify(requests));
      assert.equal(messages.length,1);
      const [event]=messages;
      assert.equal(event.emitter,emitter);
      assert.equal(event.toolName,(extra.tool_name ?? "Bash").toLowerCase());
      assert.ok(!JSON.stringify(event).includes("secret-marker"));
      assert.equal(event.sessionId,input.session_id);
      assert.equal(event.projectPath,project);
      assert.equal(event.excerpt.intent,"$ "+command);
      assert.equal(event.excerpt.exitCode,code);
    }
  }
  handshake=true;
  messages.length=0;
  writeFileSync(jsonl,JSON.stringify({cwd:project,sessionId:"example",message:{
    content:[{type:"tool_use",name:"Bash",input:{command,exit_code:2}}]
  }})+"\n");
  const watcher=spawn(binary("watcher"),[],{env,cwd:dir,windowsHide:true,timeout:6000});
  const closed=once(watcher,"close");
  try {
    await once(server,"received",{signal:AbortSignal.timeout(5000)});
    assert.equal(messages.length,1);
    assert.equal(messages[0].emitter,"claude-code-watcher");
    assert.equal(messages[0].excerpt.intent,"$ "+command);
    assert.equal(messages[0].excerpt.exitCode,undefined);
  } finally {
    watcher.kill();
    await closed;
  }
});
