use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Subscriber};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::UserStateConfig;
use crate::observability::config::{
    EnvSource, LogFormat, ObservabilityConfig, known_secrets, normalize_filter_level,
    resolve_observability_config,
};
use crate::observability::exporter::LogExporter;
use crate::observability::format::{
    OtlpLogRecord, build_log_record, format_text_line, json_line, now_timestamp,
};
use crate::observability::redact::Redactor;

static GLOBAL_EXPORTER: OnceLock<Arc<crate::observability::exporter::ExporterShared>> =
    OnceLock::new();

pub enum LogSink {
    Stderr,
    File(std::fs::File),
    Sink,
}

impl LogSink {
    pub fn write_line(&mut self, line: &str) {
        match self {
            LogSink::Stderr => {
                let mut stderr = io::stderr().lock();
                let _ = writeln!(stderr, "{line}");
            }
            LogSink::File(file) => {
                let _ = writeln!(file, "{line}");
                let _ = file.flush();
            }
            LogSink::Sink => {}
        }
    }
}

/// Shared sink used by the tracing layer and the exporter worker for internal
/// warnings (which must never be re-injected into the exporter queue).
pub struct SharedSink {
    writer: Mutex<LogSink>,
    cfg: Arc<ObservabilityConfig>,
    redactor: Arc<Redactor>,
}

impl SharedSink {
    pub fn new(sink: LogSink, cfg: Arc<ObservabilityConfig>, redactor: Arc<Redactor>) -> Self {
        Self {
            writer: Mutex::new(sink),
            cfg,
            redactor,
        }
    }

    pub fn config(&self) -> &ObservabilityConfig {
        &self.cfg
    }

    pub fn write_line(&self, line: &str) {
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        writer.write_line(line);
    }

    /// Write a local warning directly to the sink without going through
    /// `tracing` (prevents exporter error loops and never touches the TUI screen).
    pub fn internal_warning(&self, message: &str, fields: &[(&str, Value)]) {
        let (timestamp, _) = now_timestamp();
        let mut map = BTreeMap::new();
        for (key, value) in fields {
            map.insert((*key).to_string(), value.clone());
        }
        let record = build_log_record(
            &self.cfg,
            &self.redactor,
            &timestamp,
            "warn",
            "phonecam::observability",
            message,
            &map,
        );
        let line = match self.cfg.log_format {
            LogFormat::Json => json_line(&record),
            LogFormat::Text => format_text_line(&record),
        };
        self.write_line(&line);
    }
}

#[derive(Default)]
struct FieldCollector {
    fields: BTreeMap<String, Value>,
}

impl FieldCollector {
    fn insert(&mut self, field: &Field, value: Value) {
        self.fields.insert(field.name().to_string(), value);
    }
}

impl Visit for FieldCollector {
    fn record_f64(&mut self, field: &Field, value: f64) {
        self.insert(field, json!(value));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert(field, json!(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field, json!(value));
    }

    fn record_i128(&mut self, field: &Field, value: i128) {
        self.insert(field, Value::String(value.to_string()));
    }

    fn record_u128(&mut self, field: &Field, value: u128) {
        self.insert(field, Value::String(value.to_string()));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert(field, json!(value));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.insert(field, Value::String(value.to_string()));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.insert(field, Value::String(format!("{value:?}")));
    }
}

struct SpanFields(BTreeMap<String, Value>);

pub struct ObservabilityLayer {
    sink: Arc<SharedSink>,
    exporter: Option<LogExporter>,
    dropped: AtomicU64,
}

impl ObservabilityLayer {
    pub fn new(sink: Arc<SharedSink>, exporter: Option<LogExporter>) -> Self {
        Self {
            sink,
            exporter,
            dropped: AtomicU64::new(0),
        }
    }
}

impl<S> Layer<S> for ObservabilityLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id) {
            let mut collector = FieldCollector::default();
            attrs.record(&mut collector);
            span.extensions_mut().insert(SpanFields(collector.fields));
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id) {
            let mut collector = FieldCollector::default();
            values.record(&mut collector);
            if let Some(span_fields) = span.extensions_mut().get_mut::<SpanFields>() {
                span_fields.0.extend(collector.fields);
            }
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let mut fields: BTreeMap<String, Value> = BTreeMap::new();
        if let Some(scope) = ctx.event_scope(event) {
            for span in scope.from_root() {
                if let Some(span_fields) = span.extensions().get::<SpanFields>() {
                    fields.extend(span_fields.0.clone());
                }
            }
        }
        let mut event_collector = FieldCollector::default();
        event.record(&mut event_collector);
        // Event fields override span fields with the same name.
        fields.extend(event_collector.fields);

        let message = fields
            .remove("message")
            .map(|value| match value {
                Value::String(s) => s,
                other => other.to_string(),
            })
            .unwrap_or_default();

        let level = event.metadata().level().as_str().to_ascii_lowercase();
        let (timestamp, unix_nanos) = now_timestamp();
        let cfg = self.sink.config();
        let record = build_log_record(
            cfg,
            &self.sink.redactor,
            &timestamp,
            &level,
            event.metadata().target(),
            &message,
            &fields,
        );
        let json = json_line(&record);
        let line = match cfg.log_format {
            LogFormat::Json => json.clone(),
            LogFormat::Text => format_text_line(&record),
        };
        self.sink.write_line(&line);

        if let Some(exporter) = &self.exporter {
            let otlp_record = OtlpLogRecord::from_record(&unix_nanos, &level, &json);
            if !exporter.push(otlp_record) {
                let dropped = self.dropped.fetch_add(1, Ordering::Relaxed) + 1;
                if dropped == 1 || dropped.is_multiple_of(100) {
                    self.sink.internal_warning(
                        "observability exporter queue unavailable; dropping log records",
                        &[("dropped_total", json!(dropped))],
                    );
                }
            }
        }
    }
}

/// Register the exporter for `flush_global`.
pub fn register_global_exporter(shared: Arc<crate::observability::exporter::ExporterShared>) {
    let _ = GLOBAL_EXPORTER.set(shared);
}

/// Flush the exporter queue (waits up to `timeout`).
pub fn flush_global(timeout: Duration) {
    if let Some(shared) = GLOBAL_EXPORTER.get() {
        shared.flush(timeout);
    }
}

fn resolve_tui_log_path(
    cli_log_file: Option<&str>,
    user_cfg: &UserStateConfig,
    env: &EnvSource,
) -> std::path::PathBuf {
    cli_log_file
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| env.get("PHONECAM_LOG_FILE").map(std::path::PathBuf::from))
        .or_else(|| {
            user_cfg
                .log_file
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(std::path::PathBuf::from)
        })
        .unwrap_or_else(crate::util::default_log_file)
}

/// Initialize structured logging (text/json), the optional direct OTLP/HTTP
/// exporter, and the TUI-safe file sink.
pub fn init_logging(
    cli_level: Option<&str>,
    cli_format: Option<&str>,
    cli_log_file: Option<&str>,
    user_cfg: &UserStateConfig,
    is_tui: bool,
) {
    let env = EnvSource::from_process_with_dotenv();
    let cfg = resolve_observability_config(cli_level, cli_format, user_cfg, &env);
    let redactor = Redactor::new(known_secrets(&cfg, &env));
    let filter_str = normalize_filter_level(&cfg.log_level);
    let filter = EnvFilter::try_new(&filter_str).unwrap_or_else(|_| EnvFilter::new("info"));

    // Never write tracing logs to stderr while the raw-mode TUI owns the screen.
    let sink = if is_tui {
        let log_path = resolve_tui_log_path(cli_log_file, user_cfg, &env);
        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match OpenOptions::new().create(true).append(true).open(&log_path) {
            Ok(file) => LogSink::File(file),
            Err(_) => LogSink::Sink,
        }
    } else {
        LogSink::Stderr
    };

    let cfg = Arc::new(cfg);
    let redactor = Arc::new(redactor);
    let shared_sink = Arc::new(SharedSink::new(sink, cfg.clone(), redactor));

    let exporter = LogExporter::start((*cfg).clone(), shared_sink.clone());
    if let Some(exporter) = &exporter {
        register_global_exporter(exporter.shared());
    }
    let layer = ObservabilityLayer::new(shared_sink, exporter);

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(layer)
        .try_init();
}
