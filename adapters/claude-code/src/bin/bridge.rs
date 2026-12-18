//! Claude Code hook bridge. Invalid input or a failed POST never stops the agent.
use kvba_adapters::{common::*, post_event};
use serde_json::{Value, json};
use std::io::Read;

fn main() {
    let input = std::io::stdin().lock().take(1024 * 1024);
    let event = serde_json::from_reader(input).ok().as_ref().and_then(normalize);
    let _ = event.as_ref().map(post_event);
}

fn normalize(h: &Value) -> Option<Value> {
    let env = std::env::var("CLAUDE_PROJECT_DIR").unwrap_or_default();
    let project_path = h["cwd"].as_str().filter(|s| !s.is_empty()).unwrap_or(&env);
    let session_id = h["session_id"].as_str().unwrap_or_default();
    let (emitter, event_type) = ("claude-code-bridge", "turn.ended");
    let mut spec = EventSpec { emitter, event_type, project_path, session_id, ..Default::default() };
    let text;
    let (name, input) = (h["tool_name"].as_str().unwrap_or_default(), &h["tool_input"]);
    spec.intent = match h["hook_event_name"].as_str()? {
        "PostToolUse" if h["is_interrupt"] != true => {
            return tool_event(name, input, Some(&h["tool_response"]), project_path, session_id);
        }
        "PostToolUseFailure" if matches!(name, "Bash" | "PowerShell") => {
            // Only the leading status line is structured. Drop all error text.
            let command = input["command"].as_str()?.trim();
            let first = h["error"].as_str()?.lines().next()?.strip_prefix("Exit code ")?;
            let code = first.parse::<i32>().ok()?;
            if code == 0
                || code.to_string() != first
                || command.is_empty()
                || h.get("is_interrupt").is_some_and(|v| v != false)
                || input["run_in_background"] == true
            {
                return None;
            }
            return tool_event(name, &json!({"command":command}), Some(&json!({"exit_code":code})), project_path, session_id);
        }
        "UserPromptSubmit" => {
            let prompt = h["prompt"].as_str().unwrap_or_default();
            (spec.event_type, spec.tool_name) = ("message.updated", "prompt");
            (spec.diff_head, spec.flags) = (prompt, scan_flags(prompt, ""));
            text = format!("用户提示:{}", prompt.chars().take(200).collect::<String>());
            &text
        }
        "SessionEnd" => {
            spec.event_type = "session.ended";
            text = format!("会话结束({})", h["reason"].as_str().unwrap_or("other"));
            &text
        }
        "SubagentStop" => "子代理回合结束",
        "Stop" if h["stop_hook_active"] == true => "回合结束(停止钩子应答)",
        "Stop" => "回合结束",
        _ => return None,
    };
    Some(build_event(spec))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_accept_an_actual_shell_exit_header() {
        let h = json!({"hook_event_name":"PostToolUseFailure","tool_name":"Bash","error":"Exit code 2\nsecret",
            "tool_input":{"command":"npm test","diff":"secret"},"tool_response":{"exit_code":0}});
        let ev = normalize(&h).unwrap();
        assert_eq!(ev["excerpt"]["exitCode"], 2);
        assert!(!ev.to_string().contains("secret"));
        for (k, v) in [
            ("tool_name", json!("Other")),
            ("error", json!("not run\nExit code 1")),
            ("error", json!("Exit code 0")),
            ("error", json!("Exit code -2147483649")),
            ("error", json!("Exit code 5!")),
            ("error", json!("Exit code 01")),
            ("is_interrupt", json!(true)),
            ("is_interrupt", json!(null)),
            ("tool_input", json!({})),
            ("tool_input", json!({"command":"cargo test","run_in_background":true})),
        ] {
            let mut ignored = h.clone();
            ignored[k] = v;
            assert!(normalize(&ignored).is_none(), "{k}");
        }
    }
    #[test]
    fn prompt_stop_and_session_end_keep_their_distinct_boundaries() {
        for (name, kind) in
            [("UserPromptSubmit", "message.updated"), ("Stop", "turn.ended"), ("SubagentStop", "turn.ended"), ("SessionEnd", "session.ended")]
        {
            let ev = normalize(&json!({"hook_event_name":name,"prompt":"TODO fetch()", "stop_hook_active":true,
                "session_id":"s1","cwd":"C:/project"}))
            .unwrap();
            assert_eq!(ev["eventType"], kind);
            assert_eq!(ev["projectPath"], "C:/project");
            assert_eq!(ev["sessionId"], "s1");
            if name == "UserPromptSubmit" {
                assert_eq!(ev["excerpt"]["hasApiCall"], true);
                assert_eq!(ev["excerpt"]["todoOrFixme"], true);
            }
        }
        assert!(normalize(&json!({"hook_event_name":"unknown"})).is_none());
        assert!(normalize(&json!({"hook_event_name":"PostToolUse","tool_name":"Task"})).is_none());
    }
}
