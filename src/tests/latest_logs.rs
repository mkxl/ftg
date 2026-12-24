use crate::latest_logs::LatestLogs;

#[test]
fn status_uses_latest_displayable_message_in_the_snapshot() {
    let entries = [
        r#"{"level":"ERROR","fields":{"error":"older error"}}"#,
        r#"{"level":"INFO","fields":{"message":"terminated client","status":"ok"}}"#,
        r#"{"level":"INFO","fields":{"key_event":"F1"}}"#,
        r#"{"level":"DEBUG","fields":{"message":"details"}}"#,
        r#"{"level":"INFO","fields":{"message":"close"},"span":{"name":"serve"}}"#,
        r#"{"level":"WARN","fields":{"message":" \n "}}"#,
        "invalid JSON",
    ]
    .map(str::to_owned);

    assert_eq!(LatestLogs::new(entries.to_vec()).status, "INFO: terminated client: ok");
    assert_eq!(LatestLogs::new(entries[2..].to_vec()).status, "");
}

#[test]
fn error_without_message_is_displayed_on_one_line() {
    let entries = vec![r#"{"level":"ERROR","fields":{"error":"write failed:\r\n\tdisk\u0007 full"}}"#.to_owned()];

    assert_eq!(LatestLogs::new(entries).status, "ERROR: write failed: disk full");
}
