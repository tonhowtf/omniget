use serde_json::json;

use super::engine::ThreadsEngine;

fn temp_db(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "omniget-threads-{name}-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("threads.db")
}

#[test]
fn turns_page_keeps_children_scoped_to_thread_and_turn() {
    use super::store;

    let dir = tempfile::tempdir().unwrap();
    let conn = store::open(&dir.path().join("threads.db")).unwrap();
    conn.execute(
        "INSERT INTO turns(turn_id, thread_id, ordinal, state, requested_at) VALUES ('turn-1', 'thread-a', 1, 'completed', 't')",
        [],
    )
    .unwrap();
    conn.execute_batch(
        "INSERT INTO messages(message_id, thread_id, turn_id, role, text, attachments_json, is_streaming, created_at, updated_at) VALUES
            ('message-first', 'thread-a', 'turn-1', 'assistant', 'first', '[]', 0, 't1', 't1'),
            ('message-cross-thread', 'thread-b', 'turn-1', 'assistant', 'foreign', '[]', 0, 't0', 't0'),
            ('message-second', 'thread-a', 'turn-1', 'assistant', 'second', '[]', 0, 't1', 't1');
         INSERT INTO activities(activity_id, thread_id, turn_id, kind, tone, summary, payload_json, sequence, created_at, updated_at) VALUES
            ('activity-second', 'thread-a', 'turn-1', 'tool', 'info', 'second', '{}', 2, 't', 't'),
            ('activity-cross-thread', 'thread-b', 'turn-1', 'tool', 'info', 'foreign', '{}', 0, 't', 't'),
            ('activity-first', 'thread-a', 'turn-1', 'tool', 'info', 'first', '{}', 1, 't', 't');",
    )
    .unwrap();

    let page = store::turns_page(&conn, "thread-a", None, 10).unwrap();
    assert_eq!(page.turns.len(), 1);
    assert_eq!(
        page.turns[0]
            .messages
            .iter()
            .map(|message| message.message_id.as_str())
            .collect::<Vec<_>>(),
        ["message-first", "message-second"]
    );
    assert_eq!(
        page.turns[0]
            .activities
            .iter()
            .map(|activity| activity.activity_id.as_str())
            .collect::<Vec<_>>(),
        ["activity-first", "activity-second"]
    );
}

#[test]
fn migration_imports_once() {
    use crate::core::llm::coordinator::append_message;
    use crate::core::llm::types::{ContentPart, Message, Role};
    let path = temp_db("migrate");
    let conv_dir = path.parent().unwrap().join("conversations");
    append_message(
        &conv_dir,
        "chat-1",
        Some("coder"),
        &Message::text(Role::User, "hello"),
    );
    append_message(
        &conv_dir,
        "chat-1",
        Some("coder"),
        &Message {
            role: Role::Assistant,
            parts: vec![
                ContentPart::Text { text: "hi".into() },
                ContentPart::ToolUse {
                    id: "c1".into(),
                    name: "fs_read".into(),
                    input: json!({"path": "a"}),
                },
            ],
        },
    );
    append_message(
        &conv_dir,
        "chat-1",
        Some("coder"),
        &Message {
            role: Role::Tool,
            parts: vec![ContentPart::ToolResult {
                tool_use_id: "c1".into(),
                content: "file".into(),
                is_error: false,
            }],
        },
    );
    append_message(
        &conv_dir,
        "help-x",
        None,
        &Message::text(Role::User, "help"),
    );
    let e = ThreadsEngine::open(&path).unwrap();
    let r1 = super::migrate::migrate_conversations(&e, &conv_dir, |_| None);
    assert_eq!(r1.imported, 1, "{r1:?}");
    let r2 = super::migrate::migrate_conversations(&e, &conv_dir, |_| None);
    assert_eq!(r2.imported, 0);
    assert_eq!(r2.skipped, 1);
    let page = e.turns_page_blocking("chat-1", None, 10).unwrap();
    assert_eq!(page.turns.len(), 1);
    assert_eq!(
        page.turns[0].activities[0].payload["data"]["output"],
        "file"
    );
    drop(e);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}
