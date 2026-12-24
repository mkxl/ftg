use crate::log_store::{LogEvent, LogStore};
use serde_json::{Value, json};
use std::{fs::File, io::Read, os::fd::OwnedFd};
use tracing_subscriber::layer::SubscriberExt;

fn capture(limit: usize, emit: impl FnOnce()) -> (Vec<LogEvent>, Vec<Value>) {
    let store = LogStore::new(limit);
    let (mut reader, writer) = std::io::pipe().unwrap();
    let file = File::from(OwnedFd::from(writer));
    let subscriber = tracing_subscriber::registry().with(store.file_layer(file));
    let mut snapshot = Vec::new();
    let mut output = String::new();

    assert!(!store.refresh(&mut snapshot));
    tracing::subscriber::with_default(subscriber, emit);
    assert_eq!(store.refresh(&mut snapshot), limit > 0);
    assert!(!store.refresh(&mut snapshot));
    reader.read_to_string(&mut output).unwrap();

    let file_events = output.lines().map(|line| serde_json::from_str(line).unwrap()).collect();

    (snapshot, file_events)
}

#[test]
fn captures_typed_fields_and_span_lifecycle_in_both_outputs() {
    let (snapshot, file) = capture(3, || {
        let span = tracing::info_span!("load", count = tracing::field::Empty);

        span.record("count", 7);
        span.in_scope(|| {
            tracing::debug!("filtered out");
            tracing::info!(target: "editor", ready = true, delta = -2, ratio = 0.5, optional = ?Some(3), "first\nsecond");
        });
    });

    assert_eq!(snapshot.len(), 3);
    assert!(snapshot.iter().map(AsRef::as_ref).eq(&file));
    assert_eq!(file[0]["fields"]["message"], "new");
    assert_eq!(file[1]["level"], "INFO");
    assert_eq!(file[1]["target"], "editor");
    assert!(file[1]["timestamp"].is_string());
    assert_eq!(file[1]["span"], json!({"name": "load", "count": 7}));
    assert_eq!(file[1]["spans"], json!([file[1]["span"]]));
    assert_eq!(
        file[1]["fields"],
        json!({"ready": true, "delta": -2, "ratio": 0.5, "optional": "Some(3)", "message": "first\nsecond"})
    );
    assert_eq!(file[2]["fields"]["message"], "close");
}

#[test]
fn history_keeps_latest_events_in_order_without_limiting_file_output() {
    for limit in [0, 2] {
        let (snapshot, file) = capture(limit, || {
            for index in 0..3 {
                tracing::info!(index);
            }
        });

        assert_eq!(file.len(), 3);
        assert_eq!(snapshot.len(), limit);
        assert!(snapshot.iter().map(AsRef::as_ref).eq(&file[3 - limit..]));
    }
}
