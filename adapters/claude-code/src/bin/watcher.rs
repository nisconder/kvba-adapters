//! JSONL 兜底 watcher(方案 C):监听 ~/.claude/projects/**/*.jsonl 增量,
//! 解析 assistant 消息中的 tool_use(edit/write/bash/read/think…),
//! 归一化后上报 KVBA。输出文件路径含空格时由脚本注入 JSON 配置。
//!
//! 通过环境变量配置:
//! - KVBA_CLAUDEDIR:Claude Code 数据根(default: ~/.claude)
//! - KVBA_WATCH_INTERVAL_MS:轮询周期(default 5000)

use kvba_adapters::{Position, common::tool_event, post_event, return_if, when};
use serde_json::Value;
use std::{
    collections::HashMap,
    env, fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

fn entries(dir: impl AsRef<Path>) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
}

fn main() {
    let home = env::var("HOME").or_else(|_| env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    let root = env::var("KVBA_CLAUDEDIR").unwrap_or_else(|_| format!("{home}/.claude"));
    let interval = env::var("KVBA_WATCH_INTERVAL_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(5000);
    let mut files = HashMap::new();
    loop {
        let entries = entries(Path::new(&root).join("projects")).flat_map(entries);
        for path in entries.filter(|p| p.extension().is_some_and(|ext| ext == "jsonl")) {
            let cursor = files.entry(path.clone()).or_default();
            let _ = tail(&path, cursor, |ev| drop(post_event(&ev)));
        }
        std::thread::sleep(Duration::from_millis(interval));
    }
}

type Cursor = (Position, String);

fn tail(path: &Path, cursor: &mut Cursor, mut emit: impl FnMut(Value)) -> io::Result<()> {
    let end = fs::metadata(path)?.len();
    return_if!(cursor.0.offset == end, Ok(()));
    when!(cursor.0.offset > end => *cursor = Cursor::default());
    let (pos, cwd) = cursor;
    pos.visit(fs::File::open(path)?, end, u64::MAX, Some((200, 1_000_000)), |row| {
        when!(let Ok(record) = serde_json::from_slice::<Value>(row) => handle(&record, cwd, &mut emit));
    })
}

fn handle(row: &Value, cwd: &mut String, emit: &mut impl FnMut(Value)) {
    let Some(msg) = row["message"].as_object() else { return };
    when!(let Some(path) = row["cwd"].as_str().filter(|s| !s.is_empty()) => path.clone_into(cwd));
    let Some(parts) = msg.get("content").and_then(Value::as_array).filter(|_| !cwd.is_empty()) else { return };
    let session = row["sessionId"].as_str().unwrap_or_default();
    let tool = |p: &Value| tool_event(p["name"].as_str().unwrap_or_default(), &p["input"], None, cwd, session);
    parts.iter().filter(|p| p["type"] == "tool_use").filter_map(tool).for_each(emit);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignores_fragments_until_complete_and_keeps_cwd_only_for_the_same_file() {
        let path = env::temp_dir().join(format!("kvba-watcher-{}.jsonl", std::process::id()));
        let meta = r#"{"cwd":"C:/demo","message":{}}"#;
        let tool = r#"{"sessionId":"s1","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"cargo test"}}]}}"#;
        let mut events = Vec::new();
        let mut cursor = Cursor::default();
        fs::write(&path, format!("{meta}\n{tool}")).unwrap();
        tail(&path, &mut cursor, |ev| events.push(ev)).unwrap();
        assert!(events.is_empty());
        fs::write(&path, format!("{meta}\n{tool}\n")).unwrap();
        tail(&path, &mut cursor, |ev| events.push(ev)).unwrap();
        tail(&path, &mut cursor, |ev| events.push(ev)).unwrap();
        fs::write(&path, format!("{tool}\n")).unwrap();
        tail(&path, &mut cursor, |ev| events.push(ev)).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["projectPath"], "C:/demo");
        assert_eq!(events[0]["excerpt"]["intent"], "$ cargo test");
        assert!(events[0]["excerpt"].get("exitCode").is_none());
    }

    #[test]
    fn a_bad_row_does_not_block_following_tools_or_invent_a_cwd() {
        let path = env::temp_dir().join(format!("kvba-rows-{}.jsonl", std::process::id()));
        let mut data = b"{\"cwd\":\"C:/old\",\"message\":{}}\n\xff\n".to_vec();
        data.extend_from_slice(b"{\"cwd\":\"C:/project\",\"message\":{\"content\":[{\"type\":\"tool_use\",\"name\":\"Edit\",\"input\":{\"file_path\":\"a.rs\"}}]}}\n");
        fs::write(&path, &data).unwrap();
        let mut events = Vec::new();
        let mut cursor = Cursor::default();
        for _ in 0..2 {
            tail(&path, &mut cursor, |e| events.push(e)).unwrap();
        }
        fs::remove_file(path).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["projectPath"], "C:/project");
    }
}
