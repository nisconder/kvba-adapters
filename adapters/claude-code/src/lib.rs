//! 项目伴读(KVBA)适配器集合:Claude Code hooks 桥 + JSONL 兜底 watcher
//!
//! 两个二进制:
//! - kvba-claude-bridge:stdin 读 hook JSON(PostToolUse/Stop)→ POST 归一化事件
//! - kvba-claude-watcher:~/.claude/projects/**/*.jsonl 增量兜底 watcher(方案 C)
//!
//! 铁律:上报失败重试 3 次后丢弃,绝不影响 Agent(始终以 0 退出)。

#[macro_use]
#[path = "../../../shared/agent.rs"]
mod agent;
mod reader;

pub use agent::EndpointInfo as Endpoint;
pub mod common;
pub use reader::Position;

use std::env;

/// KVBA 主程序数据目录(跨平台默认 + KVBA_DATA_DIR 覆盖)
pub fn kvba_data_dir() -> String {
    let path = |name| env::var(name).ok();
    path("KVBA_DATA_DIR")
        .filter(|dir| !dir.is_empty())
        .or_else(|| path("APPDATA").map(|d| format!("{d}\\dev.kvba.app")))
        .or_else(|| path("HOME").map(|d| format!("{d}/.local/share/dev.kvba.app")))
        .or_else(|| path("USERPROFILE").map(|d| format!("{d}\\AppData\\Roaming\\dev.kvba.app")))
        .unwrap_or_else(|| ".".into())
}

/// 端点信息(endpoint.json)
pub fn endpoint_path(data_dir: &str) -> String {
    format!("{}/endpoint.json", data_dir.trim_end_matches(['/', '\\']))
}

/// 读取端点信息(KVBA 未启动 → Err)
pub fn load_endpoint() -> anyhow::Result<Endpoint> {
    Ok(serde_json::from_slice(&std::fs::read(endpoint_path(&kvba_data_dir()))?)?)
}

/// 上报事件:hello 换 token → POST(kvba/events),失败指数重试 ≤3 次
pub fn post_event(ev: &serde_json::Value) -> anyhow::Result<bool> {
    let ep = load_endpoint()?;
    return_if!(ep.port == 0, Ok(false));
    use std::time::Duration;
    let client = reqwest::blocking::Client::builder().timeout(Duration::from_secs(3)).no_proxy();
    let client = client.redirect(reqwest::redirect::Policy::none()).build()?;
    let base = format!("http://127.0.0.1:{}/kvba", ep.port);
    let post = |path: &str, token: &str| client.post(format!("{base}/{path}")).header("X-KVBA-Token", token);
    let hello = post("hello", &ep.hello_token).send().and_then(|r| r.error_for_status()?.json::<serde_json::Value>());
    let token = hello.as_ref().ok().and_then(|r| r["token"].as_str()).unwrap_or(&ep.event_token);
    for delay in [0, 200, 400] {
        std::thread::sleep(Duration::from_millis(delay));
        match post("events", token).json(ev).send().and_then(|r| r.error_for_status()) {
            Ok(resp) if resp.status().is_success() => return Ok(true),
            Err(e) if delay == 400 => eprintln!("[kvba] 事件上报失败(已重试):{e}"),
            _ => {}
        }
    }
    Ok(false)
}
