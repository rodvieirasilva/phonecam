use clap::{Parser, Subcommand};

const VERSION_STR: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("PHONECAM_GIT_SHA"),
    ", ",
    env!("PHONECAM_BUILD_TIMESTAMP"),
    ")"
);

#[derive(Parser, Debug, Clone, PartialEq, Eq)]
#[command(
    name = "phonecam",
    author = "Rodrigo Vieira",
    version = VERSION_STR,
    about = "High-performance smartphone webcam virtual device manager for Omarchy"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    /// Launch the GTK4 / Libadwaita desktop user interface (default)
    #[arg(long)]
    pub gui: bool,

    /// Launch interactive terminal dashboard with auto-detach on any key
    #[arg(long, short = 't')]
    pub tui: bool,

    /// Start streaming immediately in headless mode
    #[arg(long)]
    pub start: bool,

    /// Stop streaming and detach virtual video device immediately
    #[arg(long, short = 'd')]
    pub detach: bool,

    /// Check connection and print current status
    #[arg(long, short = 's')]
    pub status: bool,

    /// List available camera IDs from connected smartphone
    #[arg(long)]
    pub list_cameras: bool,

    /// Emit machine-readable JSON output for CLI inspection commands (--status, --list-cameras, version, doctor)
    #[arg(long)]
    pub json: bool,

    /// Camera facing direction: 'back' or 'front' (default from config.toml: back)
    #[arg(long, short = 'f')]
    pub facing: Option<String>,

    /// Specific device camera id to mirror (e.g. 0, 1, 2)
    #[arg(long)]
    pub camera_id: Option<u32>,

    /// Video capture resolution (default from config.toml: 1920x1080)
    #[arg(long, short = 'r')]
    pub res: Option<String>,

    /// Camera capture framerate (default: 30)
    #[arg(long)]
    pub fps: Option<u32>,

    /// Camera capture aspect ratio crop (e.g. 16:9, 4:3, 1:1, sensor)
    #[arg(long)]
    pub camera_ar: Option<String>,

    /// Crop area on camera sensor: width:height:x:y
    #[arg(long)]
    pub crop: Option<String>,

    /// Mirror / flip image horizontally (great for selfie webcams)
    #[arg(long, short = 'm')]
    pub mirror: bool,

    /// Flip image vertically
    #[arg(long)]
    pub flip_v: bool,

    /// Clockwise capture rotation in degrees (0, 90, 180, 270)
    #[arg(long)]
    pub rotation: Option<u32>,

    /// Invert video colors (negative effect)
    #[arg(long, short = 'i')]
    pub invert: bool,

    /// Show local on-screen preview window
    #[arg(long, short = 'p')]
    pub preview: bool,

    /// Turn on camera flashlight / torch
    #[arg(long)]
    pub torch: bool,

    /// Automatically start streaming when app is opened
    #[arg(long)]
    pub auto_start: bool,

    /// Connect to smartphone over Wi-Fi via ADB (e.g. 192.168.1.50:5555)
    #[arg(long)]
    pub wifi: Option<String>,

    /// Enable ADB TCP/IP mode on USB device (default port from config/env: 5555)
    #[arg(long)]
    pub tcpip: Option<Option<u16>>,

    /// Virtual video device number (default from config.toml/env: 10 for /dev/video10)
    #[arg(long, env = "PHONECAM_VIDEO_NR")]
    pub video_nr: Option<u32>,

    /// Virtual webcam card label exposed to Linux applications
    #[arg(long, env = "PHONECAM_CARD_LABEL")]
    pub card_label: Option<String>,

    /// v4l2loopback max_buffers parameter
    #[arg(long, env = "PHONECAM_V4L2_MAX_BUFFERS")]
    pub v4l2_max_buffers: Option<u32>,

    /// Internal HTTP API server bind host (default: 127.0.0.1)
    #[arg(long, env = "PHONECAM_BIND_HOST")]
    pub bind_host: Option<String>,

    /// Internal HTTP API server port (default from config.toml/env: 41789)
    #[arg(long, env = "PHONECAM_PORT")]
    pub port: Option<u16>,

    /// Allowed CORS origins for the local HTTP API (repeatable or comma-separated via PHONECAM_CORS_ORIGINS; empty disables CORS)
    #[arg(
        long = "cors-origin",
        env = "PHONECAM_CORS_ORIGINS",
        value_delimiter = ','
    )]
    pub cors_origins: Vec<String>,

    /// API auth token mode: 'random' (default), '' or 'none' (disabled), or a fixed secret string (prefer PHONECAM_API_TOKEN env var)
    #[arg(long, env = "PHONECAM_API_TOKEN")]
    pub api_token: Option<String>,

    /// HTTP header name used for API authentication (default: authorization)
    #[arg(long, env = "PHONECAM_AUTH_HEADER")]
    pub auth_header: Option<String>,

    /// Default ADB TCP/IP port when enabling wireless mode
    #[arg(long, env = "PHONECAM_ADB_TCPIP_PORT")]
    pub adb_tcpip_port: Option<u16>,

    /// Background health-monitor check interval in milliseconds
    #[arg(long, env = "PHONECAM_HEALTH_INTERVAL_MS")]
    pub health_interval_ms: Option<u64>,

    /// GUI status polling interval in milliseconds
    #[arg(long, env = "PHONECAM_POLL_INTERVAL_MS")]
    pub poll_interval_ms: Option<u64>,

    /// GUI local IPC HTTP timeout in milliseconds
    #[arg(long, env = "PHONECAM_HTTP_TIMEOUT_MS")]
    pub http_timeout_ms: Option<u64>,

    /// Log verbosity level (silent, error, warn, info, debug, trace)
    /// (env: OBSERVABILITY_LOG_LEVEL, LOG_LEVEL, RUST_LOG)
    #[arg(long)]
    pub log_level: Option<String>,

    /// Log output format: json (default) or text
    /// (env: OBSERVABILITY_LOG_FORMAT, LOG_FORMAT)
    #[arg(long)]
    pub log_format: Option<String>,

    /// Stream subprocess log file path (default: ${XDG_STATE_HOME:-~/.local/state}/phonecam/phonecam.log)
    #[arg(long, env = "PHONECAM_LOG_FILE")]
    pub log_file: Option<String>,
}

#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum Commands {
    /// Print build version, commit SHA, UTC timestamp, and release URL
    Version {
        /// Emit structured JSON output
        #[arg(long)]
        json: bool,
    },
    /// Diagnose system dependencies, scrcpy >= 3.0, v4l2loopback, and Secure Boot status
    Doctor {
        /// Emit structured JSON output
        #[arg(long)]
        json: bool,
    },
    /// Install PhoneCam binary, desktop launcher, icons, and configuration
    Install {
        /// Install only for the current user without system root configuration
        #[arg(long)]
        user: bool,
        /// Show planned installation actions without modifying files
        #[arg(long)]
        dry_run: bool,
    },
    /// Uninstall PhoneCam and clean up system and user files
    Uninstall {
        /// Uninstall only user files without modifying system directories
        #[arg(long)]
        user: bool,
        /// Show planned removal actions without deleting files
        #[arg(long)]
        dry_run: bool,
    },
}
