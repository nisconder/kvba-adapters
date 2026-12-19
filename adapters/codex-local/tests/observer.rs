use kvba_codex_local::{Activity, EMITTER, Event, Observer, Phase, SCHEMA, same_root};
use serde_json::{Value, json};
use std::io::Write;
use std::{
    fs,
    path::{Path, PathBuf},
};

const SESSION: &str = "11111111-2222-4333-8444-555555555555";
const FIRST: &str = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
const SECOND: &str = "aaaaaaaa-bbbb-4ccc-8ddd-ffffffffffff";
const TEXT: &str = "do-not-store-any-dialogue";
const NOW: i64 = 1_800_000_000_000;

struct Fixture {
    _dir: tempfile::TempDir,
    repo: String,
    home: PathBuf,
    file: PathBuf,
    watcher: Observer,
}

fn record(ms: i64, kind: &str, payload: Value) -> String {
    let timestamp = chrono::DateTime::from_timestamp_millis(NOW + ms).unwrap().to_rfc3339();
    let value = json!({"timestamp":timestamp,"ordinal":19,"type":kind,"payload":payload});
    format!("{value}\n")
}

fn header(repo: &str) -> String {
    record(-1000, "session_meta", json!({"id":SESSION,"cwd":repo,"source":"vscode","base_instructions":TEXT}))
}

fn start(repo: &str, id: &str, ms: i64) -> String {
    record(ms, "event_msg", json!({"type":"task_started","turn_id":id})) + &record(ms + 1, "turn_context", json!({"turn_id":id,"cwd":repo}))
}

fn finish(id: &str, ms: i64) -> String {
    record(ms, "event_msg", json!({"type":"task_complete","turn_id":id,"last_agent_message":TEXT}))
}

fn append(file: &Path, data: &str) {
    fs::OpenOptions::new().append(true).create(true).open(file).unwrap().write_all(data.as_bytes()).unwrap();
}

fn kinds(events: &[Event]) -> Vec<&str> {
    events.iter().map(|ev| ev.event_type.as_str()).collect()
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("sessions");
        let day = home.join("2023/01/12");
        fs::create_dir_all(&day).unwrap();
        let file = day.join("rollout-main.jsonl");
        let repo = dir.path().join("授权的 repo");
        fs::create_dir_all(repo.join(".git")).unwrap();
        let repo = repo.canonicalize().unwrap().to_str().unwrap().trim_start_matches(r"\\?\").to_owned();
        let watcher = Observer::new(repo.clone(), NOW);
        Self { _dir: dir, repo, home, file, watcher }
    }
    fn poll(&mut self, delta: i64) -> (Phase, Vec<Event>) {
        let batch = self.watcher.poll(&self.home, NOW + delta);
        (batch.activity.phase, batch.events)
    }
}

#[test]
fn private_activity_bridges_a_busy_turn_but_respects_a_full_quiet_interval() {
    for (idle, expected) in [(899, 0), (900, 1400)] {
        let mut f = Fixture::new();
        let activity = record(500_000, "response_item", json!({"text": TEXT}));
        let finish_at = (500 + idle) * 1000;
        append(&f.file, &(header(&f.repo) + &start(&f.repo, FIRST, 0) + &activity + &finish(FIRST, finish_at)));
        let (_, events) = f.poll(finish_at);
        assert_eq!(kinds(&events), ["turn.started", "turn.ended"]);
        let encoded = serde_json::to_string(&events).unwrap();
        assert!(!encoded.contains(TEXT));
        let replay: Vec<Event> = serde_json::from_str(&encoded).unwrap();
        assert_eq!(replay, events);
        assert_eq!(events[1].excerpt.active_since.unwrap_or(events[1].ts), NOW / 1000 + expected);
    }
}

#[test]
fn first_poll_keeps_turns_finished_since_opt_in_and_skips_the_disconnected_gap() {
    let mut f = Fixture::new();
    append(
        &f.file,
        &(header(&f.repo) + &start(&f.repo, FIRST, -1200) + &finish(FIRST, -400) + &start(&f.repo, SECOND, 300) + &finish(SECOND, 1000)),
    );
    let (_, events) = f.poll(1800);
    assert_eq!(kinds(&events), ["turn.started", "turn.ended"]);
    let mut restart = Observer::new(f.repo.clone(), NOW + 2100);
    assert!(restart.poll(&f.home, NOW + 2100).events.is_empty());
}

#[test]
fn joins_open_turn_without_replaying_history_or_conversation() {
    let mut f = Fixture::new();
    append(&f.file, &(header(&f.repo) + &start(&f.repo, FIRST, -900) + &finish(FIRST, -600) + &start(&f.repo, SECOND, -500)));
    let (phase, mut events) = f.poll(0);
    assert_eq!(phase, Phase::Active);
    assert_eq!(kinds(&events), ["turn.started"]);
    assert!(f.poll(2).1.is_empty());
    let fake = json!({"type":"message","text":TEXT,"data":finish(SECOND, 3)});
    append(&f.file, &record(3, "response_item", fake));
    assert_eq!(f.poll(4).0, Phase::Active);
    append(&f.file, &finish(SECOND, 5));
    let (phase, ending) = f.poll(5);
    assert_eq!(phase, Phase::Ended);
    assert_eq!(kinds(&ending), ["turn.ended"]);
    events.extend(ending);
    let encoded = serde_json::to_string(&events).unwrap();
    for raw in [TEXT, FIRST, SECOND, SESSION] {
        assert!(!encoded.contains(raw));
    }
    assert!(events.iter().all(|ev| ev.project_path == f.repo && ev.schema == SCHEMA && ev.emitter == EMITTER));
    append(&f.file, &finish(SECOND, 5));
    assert!(f.poll(6).1.is_empty());
    f.watcher = Observer::new(f.repo.clone(), NOW + 7);
    assert_eq!(f.poll(7).0, Phase::Waiting);
    assert!(f.poll(8).1.is_empty());
}

#[test]
fn oversized_partial_line_cannot_inject_a_tail_boundary() {
    let mut f = Fixture::new();
    append(&f.file, &(header(&f.repo) + &start(&f.repo, FIRST, 0)));
    assert_eq!(kinds(&f.poll(2).1), ["turn.started"]);
    append(&f.file, &"x".repeat(560 * 1024));
    assert!(f.poll(3).1.is_empty());
    // This looks like a record but is still part of the oversized line.
    append(&f.file, &finish(FIRST, 4));
    assert_eq!(f.poll(5).0, Phase::Active);
    append(&f.file, &finish(FIRST, 6));
    assert_eq!(kinds(&f.poll(7).1), ["turn.ended"]);
}

#[test]
fn exact_project_required_in_both_headers_and_turns() {
    let mut f = Fixture::new();
    let other = format!("{}-other", f.repo);
    append(&f.file, &(header(&other) + &start(&f.repo, FIRST, 1) + &finish(FIRST, 10)));
    let second = f.file.with_file_name("rollout-secondary.jsonl");
    append(&second, &(header(&f.repo) + &start(&other, SECOND, 2) + &finish(SECOND, 12)));
    let third = f.file.with_file_name("rollout-unconfirmed.jsonl");
    append(&third, &(header(&f.repo) + &record(3, "event_msg", json!({"type":"task_started","turn_id":FIRST})) + &finish(FIRST, 25)));
    let (phase, events) = f.poll(30);
    assert_eq!(phase, Phase::Waiting);
    assert!(events.is_empty());
    assert!(same_root(&f.repo, &format!("{}/", f.repo)));
    assert!(!same_root(&f.repo, &other));
}

#[test]
fn partial_records_quiet_resume_and_aborted_turns() {
    let mut f = Fixture::new();
    let header = header(&f.repo);
    append(&f.file, &header[..12]);
    assert_eq!(f.poll(0).0, Phase::Waiting);
    append(&f.file, &(header[12..].to_owned() + &start(&f.repo, FIRST, 0)));
    let (_, mut events) = f.poll(1);
    assert_eq!(f.poll(130_000).0, Phase::Quiet);
    let live = record(130_001, "token_usage_record", json!({}));
    append(&f.file, &live[..20]);
    assert_eq!(f.poll(130_001).0, Phase::Quiet);
    append(&f.file, &live[20..]);
    assert_eq!(f.poll(130_002).0, Phase::Active);
    append(&f.file, &finish(SECOND, 130_003));
    assert!(f.poll(130_003).1.is_empty());
    append(&f.file, &record(130_004, "event_msg", json!({"type":"turn_aborted","turn_id":FIRST})));
    let (phase, interrupted) = f.poll(130_004);
    assert_eq!(phase, Phase::Interrupted);
    assert_eq!(kinds(&interrupted), ["turn.aborted"]);
    events.extend(interrupted);
    append(&f.file, &(start(&f.repo, SECOND, 130_005) + &finish(SECOND, 130_020)));
    let (_, completed) = f.poll(130_020);
    assert_eq!(kinds(&completed), ["turn.started", "turn.ended"]);
    events.extend(completed);
    assert_eq!(kinds(&events), ["turn.started", "turn.aborted", "turn.started", "turn.ended"]);
}

#[test]
fn concurrent_turns_fast_boundaries_and_truncation() {
    let mut f = Fixture::new();
    append(&f.file, &(header(&f.repo) + &start(&f.repo, FIRST, 1) + &finish(FIRST, 10) + &start(&f.repo, SECOND, 12) + &finish(SECOND, 20)));
    let concurrent = f.file.with_file_name("rollout-ongoing.jsonl");
    let another = header(&f.repo).replace(SESSION, "32132132-2222-4333-8444-555555555555");
    append(&concurrent, &(another + &start(&f.repo, FIRST, 3)));
    let (phase, events) = f.poll(25);
    assert_eq!(phase, Phase::Active);
    assert_eq!(events.len(), 5);
    let fps: std::collections::HashSet<_> = events.iter().map(|e| &e.id).collect();
    assert_eq!(fps.len(), 5);
    fs::write(&concurrent, b"").unwrap();
    let (phase, events) = f.poll(26);
    assert_eq!(phase, Phase::Ended);
    assert!(events.is_empty());
}

#[test]
fn reopening_a_compacted_turn_uses_the_real_start_not_the_repeated_context() {
    let mut f = Fixture::new();
    let started = -1_800_000;
    append(&f.file, &(header(&f.repo) + &start(&f.repo, FIRST, started)));
    append(&f.file, &"x".repeat(3 * 1024 * 1024));
    let context = record(-10_000, "turn_context", json!({"turn_id":FIRST,"cwd":f.repo}));
    append(&f.file, &format!("\n{context}"));
    let batch = f.watcher.poll(&f.home, NOW);
    assert_eq!(kinds(&batch.events), ["turn.started"]);
    let session = &batch.activity.sessions[0];
    assert_eq!(session.started_at, (NOW + started) / 1000);
    assert_eq!(batch.events[0].ts, session.started_at);
    assert_eq!(session.last_activity_at, (NOW - 10_000) / 1000);
    append(&f.file, &finish(FIRST, 3000));
    let batch = f.watcher.poll(&f.home, NOW + 3010);
    assert_eq!(kinds(&batch.events), ["turn.ended"]);
    assert_eq!(batch.activity.sessions[0].started_at, (NOW + started) / 1000);
}

#[test]
fn long_turn_can_be_joined_after_large_outputs_and_completed_once() {
    let mut f = Fixture::new();
    let big = "x".repeat(9 * 1024 * 1024);
    append(&f.file, &(header(&f.repo) + &start(&f.repo, FIRST, -400_000)));
    append(&f.file, &big);
    append(&f.file, &("\n".to_owned() + &record(1, "token_usage_record", json!({}))));
    let (phase, events) = f.poll(2);
    assert_eq!(phase, Phase::Active);
    assert_eq!(kinds(&events), ["turn.started"]);
    append(&f.file, &big);
    append(&f.file, &("\n".to_owned() + &finish(FIRST, 3)));
    assert_eq!(kinds(&f.poll(4).1), ["turn.ended"]);
    f.watcher = Observer::new(f.repo.clone(), NOW + 5);
    assert_eq!(f.poll(6).0, Phase::Waiting);
    append(&f.file, &(start(&f.repo, SECOND, 10) + &finish(SECOND, 12)));
    assert_eq!(kinds(&f.poll(13).1), ["turn.started", "turn.ended"]);
    f.watcher = Observer::new(f.repo.clone(), NOW + 14);
    assert!(f.poll(15).1.is_empty());
}

#[test]
fn foreign_main_is_visible_only_on_request_and_never_produces_events() {
    let mut f = Fixture::new();
    let other = "a-private-project-name";
    let foreign = f.file.with_file_name("rollout-other.jsonl");
    let other_id = "bbbbbbbb-2222-4333-8444-555555555555";
    let data = (header(other) + &start(other, SECOND, 2)).replace(SESSION, other_id);
    append(&f.file, &(header(&f.repo) + &start(&f.repo, FIRST, 0)));
    append(&foreign, &data);
    append(&f.file.with_file_name("rollout-zcopy.jsonl"), &data);
    let child = record(1, "session_meta", json!({"id":FIRST,"cwd":f.repo,"source":{"subagent":{"other":"background"}}}));
    append(&f.file.with_file_name("rollout-sub.jsonl"), &(child + &start(&f.repo, SECOND, 3)));
    let batch = f.watcher.poll(&f.home, NOW + 5);
    assert_eq!(batch.activity.sessions.len(), 1);
    f.watcher = Observer::new(f.repo.clone(), NOW);
    f.watcher.set_visibility(true, false);
    let batch = f.watcher.poll(&f.home, NOW + 6);
    assert_eq!(batch.activity.sessions.len(), 2);
    assert!(batch.activity.sessions[0].linked);
    assert!(!batch.activity.sessions[1].linked);
    assert_eq!(kinds(&batch.events), ["turn.started"]);
    let visible = serde_json::to_string(&batch.activity).unwrap();
    assert!(!visible.contains(other) && !visible.contains(other_id) && !visible.contains("key"));
    append(&f.file, &finish(FIRST, 8));
    let batch = f.watcher.poll(&f.home, NOW + 10);
    assert_eq!(batch.activity.phase, Phase::Ended);
    assert_eq!(batch.activity.sessions[1].phase, Phase::Active);
    assert_eq!(kinds(&batch.events), ["turn.ended"]);
    append(&foreign, &finish(SECOND, 500));
    let batch = f.watcher.poll(&f.home, NOW + 600);
    assert_eq!(batch.activity.sessions[1].phase, Phase::Ended);
    assert!(batch.events.is_empty());
    let batch = f.watcher.poll(&f.home, NOW + 610_000);
    assert!(batch.activity.sessions.is_empty());
    assert_eq!(batch.activity.recent.len(), 2);
    assert!(!batch.activity.recent[0].linked);
    f.watcher = Observer::new(f.repo.clone(), NOW + 610_001);
    f.watcher.set_visibility(true, false);
    let batch = f.watcher.poll(&f.home, NOW + 610_002);
    assert_eq!(batch.activity.phase, Phase::Waiting);
    assert_eq!(batch.activity.recent.len(), 2);
    assert!(batch.events.is_empty());
    let batch = f.watcher.poll(&f.home, NOW + 86_402_000);
    assert!(batch.activity.recent.is_empty() && batch.activity.sessions.is_empty());
    assert!(batch.events.is_empty());
}

#[test]
fn named_status_only_exposes_a_basename_and_drops_it_on_opt_out() {
    let mut f = Fixture::new();
    let path = r"\\?\C:\private-parent\目录 A\";
    let another = f.file.with_file_name("rollout-second.jsonl");
    let child = (header("/secret-root/ui") + &start("/secret-root/ui/", SECOND, 1)).replace(SESSION, "bbbbbbbb-2222-4333-8444-555555555555");
    append(&f.file, &(header(path) + &start(path, FIRST, 1)));
    append(&another, &child);
    f.watcher.set_visibility(true, true);
    let batch = f.watcher.poll(&f.home, NOW + 10);
    let json = serde_json::to_string(&batch.activity).unwrap();
    assert!(json.contains("目录 A") && json.contains(r#""projectName":"ui""#));
    for forbidden in ["private-parent", "secret-root", "cwd", TEXT, SESSION, FIRST, SECOND] {
        assert!(!json.contains(forbidden));
    }
    assert!(batch.events.is_empty());
    append(&f.file, &finish(FIRST, 20));
    let batch = f.watcher.poll(&f.home, NOW + 21);
    assert!(batch.events.is_empty());
    assert_eq!(batch.activity.sessions[0].project_name.as_deref(), Some("目录 A"));
    f.watcher.set_visibility(true, false);
    let batch = f.watcher.poll(&f.home, NOW + 22);
    assert!(batch.activity.sessions.iter().all(|s| s.project_name.is_none()));
    assert!(batch.events.is_empty());
    f.watcher.set_visibility(false, true);
    assert!(f.watcher.poll(&f.home, NOW + 23).activity.sessions.is_empty());
}

#[test]
fn visibility_toggle_preserves_local_turn_and_forgets_other_rows() {
    let mut f = Fixture::new();
    append(&f.file, &(header(&f.repo) + &start(&f.repo, FIRST, 1)));
    let outside = f.file.with_file_name("rollout-other.jsonl");
    let data = (header("other") + &start("other", SECOND, 2)).replace(SESSION, "bbbbbbbb-2222-4333-8444-555555555555");
    append(&outside, &data);
    assert_eq!(kinds(&f.poll(3).1), ["turn.started"]);
    f.watcher.set_visibility(true, false);
    let batch = f.watcher.poll(&f.home, NOW + 4);
    assert_eq!(batch.activity.sessions.len(), 2);
    assert!(batch.events.is_empty());
    f.watcher.set_visibility(false, false);
    append(&f.file, &finish(FIRST, 5));
    append(&outside, &finish(SECOND, 6));
    let batch = f.watcher.poll(&f.home, NOW + 7);
    assert_eq!(kinds(&batch.events), ["turn.ended"]);
    assert_eq!(batch.activity.sessions.len(), 1);
    assert!(batch.activity.sessions[0].linked && batch.activity.recent.is_empty());
}

#[test]
fn unavailable_directory_recovers_and_archived_sessions_stop_reporting() {
    let mut f = Fixture::new();
    let missing = f.home.join("missing");
    assert_eq!(f.watcher.poll(&missing, NOW).activity.phase, Phase::Unavailable);
    append(&f.file, &(header(&f.repo) + &start(&f.repo, FIRST, 10)));
    assert_eq!(f.poll(15).0, Phase::Active);
    std::fs::rename(&f.file, f.file.with_file_name("archived.jsonl")).unwrap();
    assert_eq!(f.poll(16).0, Phase::Waiting);
}

#[test]
fn wire_contract_omits_payloads_and_keeps_stable_identifiers() {
    let mut f = Fixture::new();
    let command = record(1_500, "response_item", json!({"type":"function_call","arguments":"command-canary","name":"shell"}));
    append(&f.file, &(header(&f.repo) + &start(&f.repo, FIRST, 1_000) + &command + &finish(FIRST, 3_000)));
    let batch = f.watcher.poll(&f.home, NOW + 3_000);
    assert!(batch.complete);
    let visible = serde_json::to_value(&batch.activity).unwrap();
    assert_eq!(
        visible,
        json!({
            "phase":"ended", "lastActivityAt":1_800_000_003, "recent":[],
            "sessions":[{"phase":"ended","startedAt":1_800_000_001,"lastActivityAt":1_800_000_003,"linked":true}]
        })
    );
    let decoded: Activity = serde_json::from_value(visible).unwrap();
    assert!(decoded.sessions[0].key.is_empty());
    let event = |kind: &str, id: &str, ts, excerpt: Value| {
        json!({
            "schema":"kvba.event.v1","emitter":"codex-local","eventType":kind,
            "sessionId":"60b8d54178c4c6232afb4b61","projectPath":f.repo,"ts":ts,
            "id":id,"excerpt":excerpt
        })
    };
    let wire = serde_json::to_value(&batch.events).unwrap();
    for private in ["command-canary", TEXT, SESSION, FIRST, "toolName", "execution"] {
        assert!(!wire.to_string().contains(private));
    }
    assert_eq!(
        wire,
        json!([
            event("turn.started", "0cea388382c2ff6115aa484c3ae1db2a", 1_800_000_001, json!({})),
            event("turn.ended", "8bed59990aaf26f2f2350cef5764c98b", 1_800_000_003, json!({"activeSince":1_800_000_001}))
        ])
    );
}

#[test]
fn partial_reads_do_not_authorize_cleanup_of_an_active_turn() {
    let mut f = Fixture::new();
    append(&f.file, &(header(&f.repo) + &start(&f.repo, FIRST, 1)));
    assert!(f.watcher.poll(&f.home, NOW + 5).complete);
    let interrupted = f.watcher.poll(&f.home.join("temporarily-missing"), NOW + 6);
    assert!(!interrupted.complete);
    assert_eq!(interrupted.activity.phase, Phase::Unavailable);
    let end = finish(FIRST, 10);
    append(&f.file, &end[..8]);
    let partial = f.watcher.poll(&f.home, NOW + 15);
    assert!(!partial.complete);
    assert!(partial.events.is_empty());
    assert_eq!(partial.activity.phase, Phase::Active);
    append(&f.file, &end[8..]);
    let full = f.watcher.poll(&f.home, NOW + 16);
    assert!(full.complete);
    assert_eq!(kinds(&full.events), ["turn.ended"]);
    // Once a full discovery confirms archival, no stale cursor may report it.
    fs::rename(&f.file, f.file.with_extension("archived")).unwrap();
    let archived = f.watcher.poll(&f.home, NOW + 20);
    assert!(archived.complete && archived.activity.sessions.is_empty());
}

#[test]
fn copied_rollouts_publish_each_identical_boundary_only_once_per_poll() {
    let mut f = Fixture::new();
    append(&f.file, &(header(&f.repo) + &start(&f.repo, FIRST, 1) + &finish(FIRST, 3)));
    fs::copy(&f.file, f.file.with_file_name("rollout-copy.jsonl")).unwrap();
    let batch = f.watcher.poll(&f.home, NOW + 10);
    assert!(batch.complete);
    assert_eq!(batch.activity.sessions.len(), 1);
    assert_eq!(kinds(&batch.events), ["turn.started", "turn.ended"]);
}

#[test]
fn a_replaced_rollout_cannot_finish_the_previous_projects_turn() {
    let mut f = Fixture::new();
    let prefix = header(&f.repo) + &start(&f.repo, FIRST, 1);
    append(&f.file, &prefix);
    assert_eq!(kinds(&f.poll(2).1), ["turn.started"]);
    // Simulate a file being reused between polls. The old byte cursor
    // lands exactly before a plausible completion in a different project.
    let other = f.repo.replace("repo", "else");
    assert_ne!(other, f.repo);
    let replacement = header(&other) + &start(&other, FIRST, 1);
    assert_eq!(prefix.len(), replacement.len());
    fs::write(&f.file, replacement + &finish(FIRST, 5)).unwrap();
    let batch = f.watcher.poll(&f.home, NOW + 10);
    assert!(batch.events.is_empty() && batch.activity.sessions.is_empty());
}

#[cfg(windows)]
#[test]
fn interrupted_file_access_can_be_retried_without_replaying_the_start() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut f = Fixture::new();
    append(&f.file, &(header(&f.repo) + &start(&f.repo, FIRST, 1)));
    assert_eq!(kinds(&f.poll(2).1), ["turn.started"]);
    append(&f.file, &finish(FIRST, 10));
    let lock = fs::OpenOptions::new().read(true).share_mode(0).open(&f.file).unwrap();
    let partial = f.watcher.poll(&f.home, NOW + 11);
    assert!(!partial.complete);
    assert!(partial.events.is_empty());
    drop(lock);
    let recovered = f.watcher.poll(&f.home, NOW + 12);
    assert!(recovered.complete);
    assert_eq!(kinds(&recovered.events), ["turn.ended"]);
}

#[test]
fn only_exact_date_tree_and_rollout_names_are_eligible() {
    let mut f = Fixture::new();
    for name in [
        "rollout-too-shallow.jsonl",
        "2024/01/01/extra/rollout-deep.jsonl",
        "2024/Jan/01/rollout-foreign.jsonl",
        "2024/01/01/notes.jsonl",
        "2024/01/01/rollout-data.jsonl.bak",
    ] {
        let path = f.home.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        append(&path, &(header(&f.repo) + &start(&f.repo, FIRST, 1)));
    }
    let batch = f.watcher.poll(&f.home, NOW + 5);
    assert!(batch.complete);
    assert!(batch.activity.sessions.is_empty() && batch.events.is_empty());
    assert!(!f.watcher.poll(Path::new("relative"), NOW + 6).complete);
}

#[cfg(unix)]
#[test]
fn linked_files_and_directories_cannot_add_sessions() {
    use std::os::unix::fs::symlink;
    let mut f = Fixture::new();
    let external = f._dir.path().join("private/01/01/rollout-linked.jsonl");
    fs::create_dir_all(external.parent().unwrap()).unwrap();
    append(&external, &(header(&f.repo) + &start(&f.repo, FIRST, 1)));
    symlink(&external, &f.file).unwrap();
    symlink(f._dir.path().join("private"), f.home.join("2024")).unwrap();
    let batch = f.watcher.poll(&f.home, NOW + 5);
    assert!(batch.activity.sessions.is_empty() && batch.events.is_empty());
}

#[cfg(windows)]
#[test]
fn windows_verbatim_paths_slashes_and_case_do_not_split_the_same_root() {
    assert!(same_root(r"\\?\C:\Users\Example\A\", "c:/users/example/a"));
    assert!(!same_root(r"C:\Users\Example\a2", "c:/users/example/a"));
    assert!(!same_root(r"C:\Users\Example\a\..", "c:/users/example/a"));
}
