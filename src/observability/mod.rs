pub mod config;
pub mod exporter;
pub mod format;
pub mod logging;
pub mod redact;

use std::backtrace::Backtrace;
use std::time::Duration;

pub use config::{
    EnvSource, LogFormat, ObservabilityConfig, known_secrets, resolve_observability_config,
};
pub use format::{
    OtlpLogRecord, build_log_record, build_otlp_payload, build_otlp_payload_for_record,
    format_text_line, json_line, now_timestamp, sanitize_text, timestamp_from_system_time,
};
pub use logging::init_logging;
pub use redact::{REDACTED, Redactor};

/// Error record following the stable exception log schema:
/// `event_name = "exception"`, fields `exception.type`, `exception.message`
/// and `exception.stacktrace` (rendered as a nested `exception` object).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExceptionRecord {
    pub type_name: String,
    pub message: String,
    pub stacktrace: String,
}

impl ExceptionRecord {
    pub fn new(
        type_name: impl Into<String>,
        message: impl Into<String>,
        stacktrace: impl Into<String>,
    ) -> Self {
        Self {
            type_name: type_name.into(),
            message: message.into(),
            stacktrace: stacktrace.into(),
        }
    }

    pub fn from_error<E: std::error::Error + ?Sized>(err: &E) -> Self {
        Self {
            type_name: std::any::type_name::<E>().to_string(),
            message: err.to_string(),
            stacktrace: Backtrace::force_capture().to_string(),
        }
    }

    pub fn from_anyhow(err: &anyhow::Error) -> Self {
        Self {
            type_name: "anyhow::Error".to_string(),
            message: format!("{err:#}"),
            stacktrace: Backtrace::force_capture().to_string(),
        }
    }
}

/// Emit one ERROR record with exception fields (never split across lines).
pub fn log_error(exception: &ExceptionRecord) {
    tracing::error!(
        event_name = "exception",
        exception_type = %exception.type_name,
        exception_message = %exception.message,
        exception_stacktrace = %exception.stacktrace,
        "exception"
    );
}

pub fn log_anyhow_error(err: &anyhow::Error) {
    log_error(&ExceptionRecord::from_anyhow(err));
}

/// Wait up to `timeout` for the optional OTLP exporter queue to drain.
pub fn flush(timeout: Duration) {
    logging::flush_global(timeout);
}
