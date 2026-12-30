#[cfg(feature = "gui")]
pub mod actions;
#[cfg(feature = "gui")]
pub mod actions_stream;
#[cfg(feature = "gui")]
pub mod actions_wifi;
#[cfg(feature = "gui")]
pub mod client;
#[cfg(feature = "gui")]
pub mod gtk_app;
#[cfg(feature = "gui")]
mod preview;
#[cfg(feature = "gui")]
pub mod state;
#[cfg(feature = "gui")]
pub mod theme;
#[cfg(feature = "gui")]
pub mod widgets;
#[cfg(feature = "gui")]
pub mod widgets_camera;

#[cfg(feature = "gui")]
pub fn run_desktop_ui(port: u16) -> Result<(), Box<dyn std::error::Error>> {
    gtk_app::run_gtk_app(port)
}

#[cfg(feature = "gui")]
pub fn run_desktop_ui_with_config(
    config: crate::config::AppConfig,
    api_token: Option<String>,
    shutdown_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<(), Box<dyn std::error::Error>> {
    gtk_app::run_gtk_app_with_config(config, api_token, shutdown_flag)
}

#[cfg(not(feature = "gui"))]
pub fn run_desktop_ui(_port: u16) -> Result<(), Box<dyn std::error::Error>> {
    eprintln!("Notice: PhoneCam compiled without native GTK4 GUI support.");
    Ok(())
}

#[cfg(not(feature = "gui"))]
pub fn run_desktop_ui_with_config(
    _config: crate::config::AppConfig,
    _api_token: Option<String>,
    _shutdown_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<(), Box<dyn std::error::Error>> {
    eprintln!("Notice: PhoneCam compiled without native GTK4 GUI support.");
    Ok(())
}
