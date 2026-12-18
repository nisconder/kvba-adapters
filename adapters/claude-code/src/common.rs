//! KVBA 适配器公共工具:归一化事件构造 + 信号探测(0 token)

use serde_json::{Value, json};

wire! { serde::Serialize;
    #[derive(Debug, Clone)]
    pub struct SeverityFlags { pub has_error_path: bool, pub has_api_call: bool, pub todo_or_fixme: bool }
}

/// 从 intent/diff 文本本地探测信号(不含任何 AI 调用)
pub fn scan_flags(intent: &str, diff: &str) -> SeverityFlags {
    let lower = format!("{} {}", intent.to_lowercase(), diff.to_lowercase());
    let has = |words: &[&str]| words.iter().any(|s| lower.contains(s));
    SeverityFlags {
        has_api_call: has(&["http", "curl", "fetch(", "axios", "npm ", "pip ", "go get", "bun add"]),
        has_error_path: has(&["panic!", "throw"]),
        todo_or_fixme: has(&["todo", "fixme"]),
    }
}

/// 取 `keys` 中**最长**的字符串字段(内容/差异常分散在多个字段,最长的最接近正文)。
///
/// 两侧命名都得列:Claude Code 用 snake_case(`new_string`),Trae 用 camelCase
/// (`newString`)。旧实现只查 camelCase,于是对 Claude 的 Edit 永远取不到 diff
/// —— `lineDelta` 恒为 0,G5-A 的"大改 +30"这一路直接哑掉。
pub fn longest_str(v: &Value, keys: &[&str]) -> String {
    // max_by_key picks the last tie, so walk backwards to keep the first key.
    keys.iter().rev().filter_map(|k| v[*k].as_str()).max_by_key(|s| s.len()).unwrap_or_default().to_owned()
}

/// 从 tool_input 收集受影响文件(`file_path` 单值 + `file_paths` 列表 + MultiEdit 的 edits 数组)
pub fn collect_files(input: &Value) -> Vec<String> {
    let edits = input["edits"].as_array().into_iter().flatten();
    let paths = std::iter::once(&input["file_path"])
        .chain(input["file_paths"].as_array().into_iter().flatten())
        .chain(edits.flat_map(|e| [&e["file_path"], &e["filePath"]]));
    // Preserve first-seen order: gate deduplication uses the first file.
    let mut seen = std::collections::HashSet::new();
    paths.filter_map(Value::as_str).filter(|p| seen.insert(*p)).map(str::to_owned).collect()
}

/// Claude Code 的工具名是首字母大写的,而门控的 `is_write_event` 只认规范小写名
/// (`edit` / `write` / `patch`)。**不归一化 = 这一路永远产不出审查卡。**
///
/// 这正是本 bridge 的旧缺陷:它把 `Edit` 原样上报,于是 `matches!("edit"|…)` 恒不成立,
/// Claude Code 用户只能拿到知识卡,拿不到审查卡 —— 而且现象是"应用一切正常",无从察觉。
pub fn map_tool(name: &str) -> String {
    match name {
        "MultiEdit" | "NotebookEdit" => "edit".into(),
        "SlashCommand" => "slash".into(),
        _ => name.to_lowercase(),
    }
}

wire! { serde::Serialize;
    /// 构造归一化事件所需的字段集合(集中一处,避免十余个位置参数错位)
    // Only these excerpt fields are nested. The header participates in the id separately.
    pub struct EventSpec<'a> {
        #[serde(skip)] pub emitter: &'a str, #[serde(skip)] pub event_type: &'a str, #[serde(skip)] pub tool_name: &'a str,
        #[serde(skip)] pub project_path: &'a str, #[serde(skip)] pub session_id: &'a str,
        pub files: Vec<String>, pub diff_head: &'a str, pub intent: &'a str, pub line_delta: i64,
        #[serde(flatten)] pub flags: SeverityFlags,
    }
}

/// 构造归一化事件(schema kvba.event.v1;id=blake3)
pub fn build_event(spec: EventSpec<'_>) -> Value {
    // 同一时间戳同时用于 id 哈希与最终事件,保证二者一致
    let ts = std::time::UNIX_EPOCH.elapsed().map(|d| d.as_millis() as u64).unwrap_or(0);
    let stub = json!({"emitter":spec.emitter,"eventType":spec.event_type,"ts":ts,"projectPath":spec.project_path,"intent":spec.intent});
    let id = blake3::hash(stub.to_string().as_bytes()).to_hex()[..24].to_string();
    json!({"schema":"kvba.event.v1", "id":id, "ts":ts, "emitter":spec.emitter, "eventType":spec.event_type,
           "toolName":spec.tool_name, "projectPath":spec.project_path, "sessionId":spec.session_id, "excerpt":spec})
}

/// Hooks carry an explicit response. JSONL tool-use records have inputs only.
pub fn tool_event(raw: &str, input: &Value, response: Option<&Value>, project_path: &str, session_id: &str) -> Option<Value> {
    let (tool, bridge) = (map_tool(raw), response.is_some());
    return_if!(tool == "task" || (!bridge && raw.is_empty()), None);
    let files = collect_files(input);
    let keys = ["diff", "patch", "content", "new_string", "newString", "replacement"];
    let mut diff = longest_str(input, &keys);
    if diff.is_empty() {
        let edits = input["edits"].as_array().into_iter().flatten();
        diff = edits.map(|e| longest_str(e, &keys[3..])).collect::<Vec<_>>().join("\n");
    }
    when!(let Some(result) = response.filter(|_| diff.is_empty()) => diff = longest_str(result, &keys[..2]));
    let cmd = longest_str(input, &["command", "cmd"]);
    let command = if bridge { (!cmd.is_empty()).then_some(cmd.as_str()) } else { input["command"].as_str() };
    let old = input["old_string"].as_str().or_else(|| input["oldString"].as_str()).filter(|_| bridge);
    let intent = match (command, files.first(), old) {
        (Some(c), _, _) => format!("$ {c}"),
        (_, Some(path), Some(from)) => format!("修改 {path}:{}", from.chars().take(80).collect::<String>()),
        (_, Some(path), _) => format!("编辑 {path}"),
        _ if !bridge && tool == "think" && input["content"].as_str().is_some_and(|s| !s.is_empty()) => {
            input["content"].as_str()?.chars().take(300).collect()
        }
        _ => format!("执行 {raw}"),
    };
    let emitter = if bridge { "claude-code-bridge" } else { "claude-code-watcher" };
    let (event_type, tool_name, diff_head, intent) = ("tool.completed", tool.as_str(), diff.as_str(), intent.as_str());
    let shell = matches!(tool.as_str(), "bash" | "powershell");
    let (flags, line_delta) = (scan_flags(intent, diff_head), if shell { 0 } else { diff.lines().count() as i64 });
    let spec = EventSpec { emitter, event_type, tool_name, files, diff_head, intent, flags, line_delta, project_path, session_id };
    let mut event = build_event(spec);
    let finished = shell && !cmd.trim().is_empty() && input["run_in_background"] != true;
    let code = response.filter(|r| finished && r["interrupted"] != true).and_then(|r| r.get("exit_code").or_else(|| r.get("exitCode")));
    when!(let Some(n) = code.and_then(Value::as_i64).and_then(|n| i32::try_from(n).ok()) => event["excerpt"]["exitCode"] = n.into());
    Some(event)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> EventSpec<'static> {
        EventSpec {
            emitter: "test",
            event_type: "tool.completed",
            tool_name: "edit",
            files: vec!["a.ts".to_string()],
            diff_head: "+x",
            intent: "编辑 a.ts",
            flags: SeverityFlags::default(),
            line_delta: 1,
            project_path: "C:/p",
            session_id: "s1",
        }
    }

    #[test]
    fn tool_evidence_respects_source_and_does_not_infer_exit_code() {
        let input = json!({"command":"cargo test","cmd":"ignore"});
        let bridge = |r: &Value| tool_event("Bash", &input, Some(r), "cwd", "s").unwrap();
        assert_eq!(bridge(&json!({"exit_code":101}))["excerpt"]["exitCode"], 101);
        assert_eq!(bridge(&json!({"exitCode":0}))["excerpt"]["exitCode"], 0);
        for r in [json!({"exitCode":false}), json!({"exit_code":"101"}), json!({"message":"failed"})] {
            assert!(bridge(&r)["excerpt"].get("exitCode").is_none());
        }
        let input = json!({"edits":[{"file_path":"src/auth","new_string":"first"},{"filePath":"src/b","newString":"other"}]});
        for r in [None, Some(&Value::Null)] {
            let ev = tool_event("MultiEdit", &input, r, "x", "s").unwrap();
            assert_eq!(ev["excerpt"]["diffHead"], "first\nother");
            assert_eq!(ev["excerpt"]["lineDelta"], 2);
            assert_eq!(ev["excerpt"]["files"], json!(["src/auth", "src/b"]));
        }
        assert_eq!(longest_str(&json!({"a":"hi","b":"no"}), &["a", "b"]), "hi");
    }

    #[test]
    fn build_event_schema_and_fields() {
        let ev = build_event(spec());
        assert_eq!(ev["schema"], "kvba.event.v1");
        assert_eq!(ev["emitter"], "test");
        assert_eq!(ev["projectPath"], "C:/p");
        assert!(ev["ts"].as_u64().unwrap() > 0);
        assert!(!ev["id"].as_str().unwrap().is_empty());
        assert_eq!(
            ev["excerpt"],
            json!({
                "files":["a.ts"], "diffHead":"+x", "intent":"编辑 a.ts", "lineDelta":1,
                "hasErrorPath":false, "hasApiCall":false, "todoOrFixme":false,
            })
        );
        assert_eq!(ev["excerpt"].as_object().unwrap().len(), 7);
    }

    #[test]
    fn collect_files_merges_single_and_list() {
        let input = json!({ "file_path": "a.ts", "file_paths": ["b.ts", 3, "c.ts"] });
        assert_eq!(collect_files(&input), vec!["a.ts", "b.ts", "c.ts"]);
    }

    #[test]
    fn scan_flags_detects_api_and_todo_and_error() {
        let f = scan_flags("接入 http API", "// TODO: handle throw");
        assert!(f.has_api_call);
        assert!(f.todo_or_fixme);
        assert!(f.has_error_path);
    }

    /// 回归:工具名不归一化 → 门控的 is_write_event 恒不命中 → Claude 这一路永远出不了审查卡
    #[test]
    fn map_tool_normalizes_claude_names_to_gate_vocabulary() {
        assert_eq!(map_tool("Edit"), "edit");
        assert_eq!(map_tool("MultiEdit"), "edit");
        assert_eq!(map_tool("NotebookEdit"), "edit");
        assert_eq!(map_tool("Write"), "write");
        // Bash 不是写事件:把跑命令误判成改代码,会凭空造出审查卡
        assert_eq!(map_tool("Bash"), "bash");
        assert_eq!(map_tool("Read"), "read");
        assert_eq!(map_tool("mcp__github__create_issue"), "mcp__github__create_issue");
        assert_eq!(map_tool(""), "");
    }

    /// 回归:Claude Code 的 Edit 用 snake_case,旧实现只查 camelCase → diff 恒空、lineDelta 恒 0
    #[test]
    fn longest_str_reads_claude_snake_case_and_picks_the_longest() {
        let input = json!({ "file_path": "a.ts", "old_string": "x", "new_string": "aaa\nbbb\nccc" });
        let got = longest_str(&input, &["diff", "new_string", "newString", "content"]);
        assert_eq!(got, "aaa\nbbb\nccc");
        assert_eq!(longest_str(&json!(null), &["new_string"]), "");
        assert_eq!(longest_str(&json!({ "a": 1 }), &["a"]), ""); // 非字符串字段不参与
    }

    #[test]
    fn collect_files_keeps_first_seen_order_and_reads_multiedit() {
        let input = json!({
            "file_path": "z.ts",
            "file_paths": ["a.ts", "z.ts"],
            "edits": [{ "file_path": "b.ts" }, { "filePath": "a.ts" }]
        });
        // 顺序有意义:excerpt.files[0] 参与 G6 主题级指纹,排序会让两个适配器对同一动作给出不同键
        assert_eq!(collect_files(&input), vec!["z.ts".to_string(), "a.ts".to_string(), "b.ts".to_string()]);
    }
}
