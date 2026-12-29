use adw::prelude::*;
use gtk4::gio;
use gtk4::glib;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePalette {
    pub mode: String,
    pub accent: String,
    pub background: String,
    pub dark_background: String,
    pub darker_background: String,
    pub lighter_background: String,
    pub foreground: String,
    pub bright_foreground: String,
    pub green: String,
    pub red: String,
}

impl Default for ThemePalette {
    fn default() -> Self {
        Self {
            mode: "dark".to_string(),
            accent: crate::util::get_omarchy_accent(),
            background: "#1a1b26".to_string(),
            dark_background: "#13141c".to_string(),
            darker_background: "#0e0e14".to_string(),
            lighter_background: "#24283b".to_string(),
            foreground: "#a9b1d6".to_string(),
            bright_foreground: "#c0caf5".to_string(),
            green: "#9ece6a".to_string(),
            red: "#f7768e".to_string(),
        }
    }
}

fn omarchy_state_root() -> std::path::PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| crate::util::home_dir().join(".local/state"))
}

impl ThemePalette {
    pub fn load_current() -> Self {
        let colors_path = omarchy_state_root().join("omarchy/current/theme/colors.toml");
        if let Ok(content) = std::fs::read_to_string(&colors_path) {
            let mut pal = Self::default();
            for line in content.lines() {
                let line = line.trim();
                if let Some((k, v)) = line.split_once('=') {
                    let k = k.trim();
                    let v = v.trim().trim_matches('"').trim_matches('\'');
                    match k {
                        "mode" => pal.mode = v.to_string(),
                        "accent" => pal.accent = v.to_string(),
                        "background" => pal.background = v.to_string(),
                        "dark_background" => pal.dark_background = v.to_string(),
                        "darker_background" => pal.darker_background = v.to_string(),
                        "lighter_background" => pal.lighter_background = v.to_string(),
                        "foreground" => pal.foreground = v.to_string(),
                        "bright_foreground" => pal.bright_foreground = v.to_string(),
                        "green" => pal.green = v.to_string(),
                        "red" => pal.red = v.to_string(),
                        _ => {}
                    }
                }
            }
            return pal;
        }
        Self::default()
    }
}

pub fn build_theme_css(palette: &ThemePalette) -> String {
    let accent_fg = if palette.mode == "light" {
        "#ffffff"
    } else {
        "#18181b"
    };

    let template = include_str!("theme.css");
    template
        .replace("{bg}", &palette.background)
        .replace("{fg}", &palette.bright_foreground)
        .replace("{dark_bg}", &palette.dark_background)
        .replace("{card_bg}", &palette.lighter_background)
        .replace("{accent}", &palette.accent)
        .replace("{accent_fg}", accent_fg)
}

pub fn apply_theme(provider: &gtk4::CssProvider, palette: &ThemePalette) {
    let style_manager = adw::StyleManager::default();
    if palette.mode == "light" {
        style_manager.set_color_scheme(adw::ColorScheme::ForceLight);
    } else {
        style_manager.set_color_scheme(adw::ColorScheme::ForceDark);
    }
    let css = build_theme_css(palette);
    provider.load_from_data(&css);
}

pub fn setup_theme_monitor(
    css_provider: &gtk4::CssProvider,
    current_palette: &Rc<RefCell<ThemePalette>>,
) -> Vec<gio::FileMonitor> {
    let mut monitors = Vec::new();
    let state_root = omarchy_state_root();
    let theme_dir = state_root.join("omarchy/current/theme");
    let current_dir = state_root.join("omarchy/current");

    let css_provider = css_provider.clone();
    let current_palette = current_palette.clone();

    let reload_theme = Rc::new(move || {
        let new_palette = ThemePalette::load_current();
        if new_palette != *current_palette.borrow() {
            *current_palette.borrow_mut() = new_palette.clone();
            apply_theme(&css_provider, &new_palette);
        }
    });

    for path in [&current_dir, &theme_dir] {
        if path.exists() {
            let file = gio::File::for_path(path);
            if let Ok(monitor) =
                file.monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
            {
                let cb = reload_theme.clone();
                let debounce_id = Rc::new(RefCell::new(None::<glib::SourceId>));
                let debounce_id_clone = debounce_id.clone();

                monitor.connect_changed(move |_, _, _, _| {
                    if let Some(id) = debounce_id_clone.borrow_mut().take() {
                        id.remove();
                    }
                    let cb_inner = cb.clone();
                    let debounce_id_inner = debounce_id_clone.clone();
                    let id = glib::timeout_add_local_once(
                        std::time::Duration::from_millis(80),
                        move || {
                            *debounce_id_inner.borrow_mut() = None;
                            cb_inner();
                        },
                    );
                    *debounce_id_clone.borrow_mut() = Some(id);
                });
                monitors.push(monitor);
            }
        }
    }

    monitors
}
