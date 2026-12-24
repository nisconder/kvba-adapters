const {test} = require("node:test");
const assert = require("node:assert/strict");
const {spawnSync} = require("node:child_process");
const {readFileSync} = require("node:fs");
const vm = require("node:vm");
const ts = require("typescript");
const runtime = import("../adapters/kvba-hook.mjs");
const ep = {port:56789,helloToken:"hello", eventToken:"fallback"};

test("Claude shell failure configuration and result evidence stay aligned", async () => {
  const {normalize} = await runtime;
  for(const file of ["../adapters/claude-code/hooks.settings-sample.json","../adapters/claude-code-hook/hooks.sample.json"]) {
    const {hooks:{PostToolUse:[ok],PostToolUseFailure:[bad]}} = require(file);
    assert.deepEqual(bad.hooks,ok.hooks);
    assert.equal(bad.matcher,"Bash|PowerShell");
    assert.ok(ok.matcher==="*" || /Bash\|PowerShell/.test(ok.matcher));
  }
  const command="npm run typecheck";
  const base={hook_event_name:"PostToolUseFailure",tool_name:"Bash",tool_input:{command,patch:"secret"},
    error:"Exit code 5\nsecret",tool_response:{exit_code:0,diff:"secret"}};
  const e = normalize("claude",base);
  assert.equal(e.excerpt.exitCode,5);
  assert.ok(!JSON.stringify(e).includes("secret"));
  assert.equal(normalize("trae",base),null);
  for(const arg of [{is_interrupt:true},{is_interrupt:null},{tool_name:"edit"},{tool_input:null},
    {tool_input:{command,run_in_background:true}}, ...["unknown","Exit code 01","Exit code -0","Exit code 0",
      "exit code 1","Exit code 13.","Exit code 2147483648","Exit code -2147483649","log\nExit code 2"].map(error=>({error}))])
    assert.equal(normalize("claude",{...base,...arg}),null);
});

test("Claude, Trae and Codex keep distinct tool, session and diff rules", async () => {
  const {normalize} = await runtime;
  const h = {cwd:"C:/test",session_id:"one",hook_event_name:"PostToolUse",tool_name:"MultiEdit",
    tool_input:{path:"x", file_paths:["x","y",null],edits:[{filePath:"z",new_string:"todo\nfetch()"}]},
    tool_response:{text:"exception"}};
  const ev = normalize("claude",h,1000);
  assert.equal(ev.toolName,"edit");
  assert.deepEqual(ev.excerpt.files,["x","y","z"]);
  assert.equal(ev.excerpt.lineDelta,2);
  assert.ok(ev.excerpt.hasErrorPath && ev.excerpt.hasApiCall && ev.excerpt.todoOrFixme);
  assert.equal(normalize("claude",{...h,tool_name:"Task"}),null);
  assert.equal(normalize("claude",{...h,hook_event_name:"SubagentStop"}).eventType,"turn.ended");
  assert.equal(normalize("claude",{...h,hook_event_name:"SessionEnd"}).eventType,"session.ended");
  assert.deepEqual(normalize("trae",h).excerpt.files,["x","y"]);
  const cmd = {...h,tool_name:"RunCommand",tool_input:{command:"a",cmd:"longer",content:"hidden"}};
  assert.equal(normalize("trae",cmd).toolName,"bash");
  assert.equal(normalize("trae",cmd).excerpt.intent,"$ a");
  assert.equal(normalize("claude",cmd).excerpt.intent,"$ longer");
  for(const [exit_code, expected] of [[0,0],[4,4],["3",undefined],[false,undefined],[2**33,undefined]]) {
    const code = {tool_response:{exit_code}};
    assert.equal(normalize("claude",{...cmd,...code,tool_name:"Bash"}).excerpt.exitCode,expected);
    assert.equal(normalize("trae",{...cmd,...code}).excerpt.exitCode,expected);
    assert.equal(normalize("claude",{...h,...code}).excerpt.exitCode,undefined);
  }
  assert.equal(normalize("codex",cmd),null);
  const notify = normalize("codex",{...h,type:"agent-turn-complete",thread_id:"two","input-messages":["last"]});
  assert.equal(notify.sessionId,"two");
  assert.deepEqual(notify.excerpt.files,[]);
  assert.equal(notify.excerpt.diffHead,"last");
});

test("timeout, failed handshake, token exchange and retry stay bounded and loopback-only", async t => {
  const {post} = await runtime;
  const sent=[], bodies=[];
  t.mock.method(global,"fetch",async (url, opts) => {
    assert.equal(opts.redirect,"error");
    assert.ok(opts.signal instanceof AbortSignal);
    assert.ok(url.startsWith("http://127.0.0.1:56789/kvba/"));
    sent.push(opts.headers["X-KVBA-Token"]);
    if (url.endsWith("hello")) {
      if (sent.length===1) throw new Error("offline");
      return Response.json({token:"issued"});
    }
    bodies.push(opts.body);
    return new Response("", {status:sent.length>=4?200:503});
  });
  assert.equal(await post({port:"80@example.org"},{}),false);
  let attempt = 0;
  assert.equal(await post(ep,{toJSON:() => ({id:++attempt})}),true);
  assert.deepEqual(bodies,Array(3).fill('{"id":1}'));
  assert.equal(await post(ep,{}),true);
  assert.deepEqual(sent,["hello","fallback","fallback","fallback","hello","issued"]);
});

test("all hook entry points exit 0 on absent endpoints or malformed input", () => {
  for(const [agent,dir] of Object.entries({claude:"claude-code-hook",trae:"trae-hook",codex:"codex-notify"})){
    const entry = "adapters/"+dir+"/kvba-"+agent+"-hook.mjs";
    for (const data of [null,{hook_event_name:"Stop",type:"agent-turn-complete",cwd:"C:/test"}]){
      const input = data ? JSON.stringify(data) : "{";
      const r = spawnSync(process.execPath,[entry,...(agent==="codex"?[input]:[])],{encoding:"utf8",input,timeout:5000,
        env:{...process.env,KVBA_HOOK_DEBUG:"1",KVBA_ENDPOINT:"missing/test-endpoint"}});
      assert.equal(r.status,0);
      assert.match(r.stderr,data ? /skip\/no-endpoint/ : /skip\/bad-json/);
    }
  }
});

test("shared hooks keep event data and unrecognized labels out of debug logs", () => {
  for (const [agent,dir] of Object.entries({claude:"claude-code-hook",trae:"trae-hook",codex:"codex-notify"})) {
    const entry = "adapters/"+dir+"/kvba-"+agent+"-hook.mjs";
    const canary = "private-canary\nsecond-line";
    for (const valid of [true,false]) {
      const input = JSON.stringify({type:valid ? "agent-turn-complete" : canary,
        hook_event_name:valid ? "PostToolUse" : canary, cwd:canary, session_id:canary,
        "last-assistant-message":canary, tool_name:"Bash", tool_input:{command:canary}, tool_response:canary});
      const child = spawnSync(process.execPath,[entry,...(agent==="codex" ? [input] : [])],{
        input, encoding:"utf8", timeout:5000, windowsHide:true,
        env:{...process.env, KVBA_HOOK_DEBUG:"1", KVBA_ENDPOINT:"missing/test-endpoint"}});
      assert.equal(child.status,0);
      assert.equal(child.stdout,"");
      assert.doesNotMatch(child.stderr,/canary|second-line/);
      assert.match(child.stderr,valid ? /normalized (tool.completed|turn.ended)/ : /skip\/unrecognized/);
    }
  }
});

test("opencode plugin is standalone and serializes cached arguments, errors and turn end",async () => {
  const source = readFileSync("adapters/opencode-plugin/kvba-plugin.ts","utf8");
  const entry = readFileSync(".opencode/plugins/kvba-plugin.ts","utf8");
  const compiled = ts.transpileModule(entry,{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}});
  const {outputText} = ts.transpileModule(source,{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}});
  const exports={}, events=[], project={};
  const env={exports,Date:{now:()=>1800000000000},process:{env:{}},require:name=>{
    assert.equal(name,"node:fs");
    return {readFileSync:()=>JSON.stringify(ep)};
  },AbortSignal,console,setTimeout,fetch:async (url,opts)=>{
    if(url.endsWith("hello"))return Response.json({token:"renewed"});
    assert.equal(opts.headers["X-KVBA-Token"],"renewed");
    events.push(JSON.parse(opts.body));
    return new Response();
  }};
  vm.runInNewContext(outputText,env,{timeout:1500});
  vm.runInNewContext(compiled.outputText,{exports:project,require:name=>{
    assert.equal(name,"../../adapters/opencode-plugin/kvba-plugin.ts");
    return exports;
  }},{timeout:1500});
  assert.deepEqual(Object.keys(project),["KvbaPlugin"]);
  assert.equal(project.KvbaPlugin,exports.KvbaPlugin);
  const hooks = await project.KvbaPlugin({directory:"/project",client:{app:{log:async()=>{}}}});
  const c = {callID:"id",tool:"bash",sessionID:"s"};
  await hooks["tool.execute.before"](c,{args:{command:"curl url",file_path:"meta"}});
  await hooks["tool.execute.before"]({...c,sessionID:"b"},{args:{command:"wrong command"}});
  await hooks["tool.execute.after"](c,{output:"failed",metadata:{exit:4}});
  await hooks.event({event:{type:"session.idle",properties:{sessionID:"s"}}});
  for(let n=0;n<50&&events.length<3;n++)await new Promise(r=>setTimeout(r,10));
  assert.deepEqual(events.map(e=>e.eventType),["tool.completed","tool.completed","turn.ended"]);
  assert.deepEqual(events[0].excerpt.files,["meta"]);
  assert.equal(events[0].excerpt.intent,"$ curl url");
  assert.equal(events[0].sessionId,"s");
  assert.equal(events[0].excerpt.exitCode,4);
  assert.equal(events[1].excerpt.exitCode,undefined);
  assert.ok(events[1].excerpt.hasErrorPath && events[1].excerpt.hasApiCall);
  assert.equal(events[2].sessionId,"s");
  // Two tools and their duplicate-looking error records may arrive within a single millisecond.
  for(const sessionID of ["s","b"]){
    await hooks["tool.execute.after"]({...c,sessionID,args:{command:"cargo test " + "x".repeat(50)}},
      {output:"failed",metadata:{exit:1}});
  }
  for(let n=0;n<50&&events.length<7;n++)await new Promise(r=>setTimeout(r,10));
  assert.equal(new Set(events.map(e=>e.id)).size,7);
  assert.deepEqual(events.slice(3).map(e=>e.sessionId),["s","s","b","b"]);
});

test("standalone exports run outside the repository and never overwrite a file",t => {
  const fs = require("node:fs"), path = require("node:path");
  const dir = fs.mkdtempSync(path.join(require("node:os").tmpdir(),"kvba-hook-"));
  t.after(() => fs.rmSync(dir,{recursive:true,force:true}));
  for (const agent of ["claude","trae","codex"]) {
    const file = path.join(dir,agent+".mjs");
    const pack = () => spawnSync(process.execPath,["adapters/kvba-hook.mjs","--standalone",agent,file]);
    assert.equal(pack().status,0);
    assert.notEqual(pack().status,0);
    const r = spawnSync(process.execPath,[file],{cwd:dir,encoding:"utf8",input:"{",env:{...process.env,KVBA_HOOK_DEBUG:"1"}});
    assert.equal(r.status,0);
    assert.match(r.stderr,/skip\/bad-json/);
  }
});
