use mkutils::{Logging, Utils};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fmt,
    fs::File,
    sync::{Arc, Mutex},
};
use tracing::Event;
use tracing_log::NormalizeEvent;
use tracing_serde::fields::AsMap;
use tracing_subscriber::{
    Layer, Registry,
    fmt::{
        FmtContext, FormatEvent, FormattedFields,
        format::{JsonFields, Writer},
        time::{FormatTime, SystemTime},
    },
    registry::SpanRef,
};

// mkutils::LogStore captures formatted strings. A structured capture layer in mkutils could
// retain the newest N event values and write the same values as JSON lines, replacing this store.
// Pretty-printing those values belongs to the ftg logs view.
pub type LogEvent = Arc<Value>;

#[derive(Default)]
struct History {
    events: VecDeque<LogEvent>,
    changed: bool,
}

#[derive(Clone)]
pub struct LogStore {
    limit: usize,
    history: Arc<Mutex<History>>,
}

impl LogStore {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            history: Arc::default(),
        }
    }

    pub fn file_layer(&self, file: File) -> impl Layer<Registry> + use<> {
        tracing_subscriber::fmt::layer()
            .json()
            .with_span_events(Logging::default_span_events())
            .event_format(self.clone())
            .with_writer(file)
            .with_filter(Logging::DEFAULT_LEVEL_FILTER)
    }

    fn push(&self, value: Value) {
        if self.limit == 0 {
            return;
        }

        let mut history = self.history.lock().unwrap();

        if history.events.len() == self.limit {
            history.events.pop_front();
        }

        history.events.push_back(Arc::new(value));
        history.changed = true;
    }

    pub fn refresh(&self, snapshot: &mut Vec<LogEvent>) -> bool {
        let mut history = self.history.lock().unwrap();

        if !history.changed {
            return false;
        }

        snapshot.clear();
        snapshot.extend(history.events.iter().cloned());
        history.changed = false;

        true
    }

    fn span_value(span: &SpanRef<'_, Registry>) -> Result<Value, fmt::Error> {
        // The fmt layer keeps span fields as JSON text, including updates from Span::record.
        let mut value = serde_json::from_str::<Value>(
            span.extensions()
                .get::<FormattedFields<JsonFields>>()
                .ok_or(fmt::Error)?,
        )
        .map_err(|_| fmt::Error)?;

        value["name"] = span.name().into();

        value.ok()
    }
}

impl FormatEvent<Registry, JsonFields> for LogStore {
    fn format_event(
        &self,
        ctx: &FmtContext<'_, Registry, JsonFields>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let mut timestamp = String::new();

        SystemTime.format_time(&mut Writer::new(&mut timestamp))?;

        let normalized = event.normalized_metadata();
        let metadata = normalized.as_ref().unwrap_or_else(|| event.metadata());
        let mut value = json!({
            "timestamp": timestamp,
            "level": metadata.level().as_str(),
            "target": metadata.target(),
        });

        value["fields"] = serde_json::to_value(event.field_map()).map_err(|_| fmt::Error)?;

        // Match tracing-subscriber's JSON format: `span` can be an explicit parent,
        // while `spans` describes the entered scope.
        if let Some(span) = event
            .parent()
            .and_then(|id| ctx.span(id))
            .or_else(|| ctx.lookup_current())
        {
            value["span"] = Self::span_value(&span)?;
            let spans = ctx
                .lookup_current()
                .into_iter()
                .flat_map(|span| span.scope().from_root())
                .map(|span| Self::span_value(&span))
                .collect::<Result<Vec<_>, _>>()?;

            value["spans"] = Value::Array(spans);
        }

        writeln!(writer, "{value}")?;
        self.push(value);

        ().ok()
    }
}
