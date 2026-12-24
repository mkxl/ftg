use mkutils::Utils;
use serde::{Deserialize, de::IgnoredAny};

#[derive(Default)]
pub struct LatestLogs {
    pub entries: Vec<String>,
    pub status: String,
}

#[derive(Deserialize)]
struct LogEvent {
    level: String,
    fields: LogFields,
    span: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct LogFields {
    message: Option<String>,
    error: Option<String>,
    status: Option<String>,
}

impl LogEvent {
    fn status(entry: &str) -> Option<String> {
        // With structured events from mkutils::LogStore, read these fields without reparsing JSON.
        // Retain the newest events at capacity so fresh status messages can still reach this view.
        let event = entry.to_value_from_json_slice::<Self>().ok()?;

        if !matches!(event.level.as_str(), "INFO" | "WARN" | "ERROR") {
            return None;
        }

        let message = event.fields.message.as_deref().map(str::trim);

        if event.span.is_some() && matches!(message, Some("new" | "close" | "enter" | "exit")) {
            return None;
        }

        let text = message
            .filter(|message| !str::is_empty(message))
            .or(event.fields.error.as_deref())?;
        let text = if let Some(status) = event.fields.status {
            format!("{text}: {status}")
        } else {
            text.to_owned()
        };
        // Keep controls (including embedded newlines and terminal escapes) out of the status row.
        let text = text
            .split(|c: char| c.is_whitespace() || c.is_control())
            .filter(|part| !str::is_empty(part))
            .collect::<Vec<_>>()
            .join(" ");

        (!text.is_empty()).then(|| format!("{}: {text}", event.level))
    }
}

impl LatestLogs {
    pub fn new(entries: Vec<String>) -> Self {
        let status = entries
            .iter()
            .rev()
            .find_map(|entry| LogEvent::status(entry))
            .unwrap_or_default();

        Self { entries, status }
    }
}
