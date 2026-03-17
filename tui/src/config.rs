use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct TuiConfig {
    #[serde(default = "default_daemon_host")]
    pub daemon_host: String,
    #[serde(default = "default_daemon_port")]
    pub daemon_port: u16,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_input_max_lines")]
    pub input_max_lines: usize,
    #[serde(default)]
    pub vim_mode: bool,
    #[serde(default)]
    pub custom_theme: Option<CustomThemeConfig>,
    #[serde(default)]
    pub keybindings: HashMap<String, String>,
}

fn default_daemon_host() -> String { "127.0.0.1".to_string() }
fn default_daemon_port() -> u16 { 8081 }
fn default_theme() -> String { "solarized".to_string() }
fn default_input_max_lines() -> usize { 20 }

#[derive(Debug, Clone, Deserialize)]
pub struct CustomThemeConfig {
    pub bg: Option<String>,
    pub fg: Option<String>,
    pub border: Option<String>,
    pub title: Option<String>,
    pub selected_bg: Option<String>,
    pub unread_badge: Option<String>,
    pub input_bg: Option<String>,
    pub input_fg: Option<String>,
    pub status_online: Option<String>,
    pub status_offline: Option<String>,
    pub dim: Option<String>,
    pub timestamp: Option<String>,
    pub pinned_bg: Option<String>,
}

pub fn parse_color(s: &str) -> Option<ratatui::style::Color> {
    use ratatui::style::Color;
    let s = s.trim();
    if s.starts_with('#') && s.len() == 7 {
        let r = u8::from_str_radix(&s[1..3], 16).ok()?;
        let g = u8::from_str_radix(&s[3..5], 16).ok()?;
        let b = u8::from_str_radix(&s[5..7], 16).ok()?;
        return Some(Color::Rgb(r, g, b));
    }
    match s.to_lowercase().as_str() {
        "black" => Some(Color::Black),
        "red" => Some(Color::Red),
        "green" => Some(Color::Green),
        "yellow" => Some(Color::Yellow),
        "blue" => Some(Color::Blue),
        "magenta" => Some(Color::Magenta),
        "cyan" => Some(Color::Cyan),
        "white" => Some(Color::White),
        "gray" | "grey" => Some(Color::Gray),
        "darkgray" | "darkgrey" => Some(Color::DarkGray),
        _ => None,
    }
}

impl Default for TuiConfig {
    fn default() -> Self {
        Self {
            daemon_host: default_daemon_host(),
            daemon_port: default_daemon_port(),
            theme: default_theme(),
            input_max_lines: default_input_max_lines(),
            vim_mode: false,
            custom_theme: None,
            keybindings: HashMap::new(),
        }
    }
}

impl TuiConfig {
    pub fn load(config_path: Option<&str>) -> Self {
        let candidates: Vec<PathBuf> = {
            let mut v = vec![];
            if let Some(p) = config_path {
                v.push(PathBuf::from(p));
            }
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    v.push(dir.join("tui.toml"));
                }
            }
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
            v.push(PathBuf::from(home).join(".wechat-cli").join("tui.toml"));
            v
        };

        for path in &candidates {
            if let Ok(content) = std::fs::read_to_string(path) {
                if let Ok(cfg) = toml::from_str::<TuiConfig>(&content) {
                    return cfg;
                }
            }
        }
        Self::default()
    }
}

/// Key action resolver: maps action names to configured keys or defaults.
/// Keybindings in config: `action_name = "key_combo"` e.g. `reply = "ctrl+r"`
pub fn resolve_key(bindings: &HashMap<String, String>, action: &str, default: &str) -> String {
    bindings.get(action).cloned().unwrap_or_else(|| default.to_string())
}

/// Check if given key event matches a key spec like "ctrl+r", "f", "enter", etc.
pub fn key_matches(spec: &str, code: crossterm::event::KeyCode, modifiers: crossterm::event::KeyModifiers) -> bool {
    use crossterm::event::{KeyCode, KeyModifiers};
    let parts: Vec<&str> = spec.split('+').collect();
    let (expected_mods, key_part) = if parts.len() > 1 {
        let mut mods = KeyModifiers::empty();
        for p in &parts[..parts.len() - 1] {
            match p.to_lowercase().as_str() {
                "ctrl" => mods |= KeyModifiers::CONTROL,
                "alt" => mods |= KeyModifiers::ALT,
                "shift" => mods |= KeyModifiers::SHIFT,
                _ => {}
            }
        }
        (mods, parts[parts.len() - 1])
    } else {
        (KeyModifiers::empty(), parts[0])
    };

    if modifiers != expected_mods {
        return false;
    }

    match key_part.to_lowercase().as_str() {
        "enter" => code == KeyCode::Enter,
        "esc" => code == KeyCode::Esc,
        "tab" => code == KeyCode::Tab,
        "backspace" | "bs" => code == KeyCode::Backspace,
        "delete" | "del" => code == KeyCode::Delete,
        "up" => code == KeyCode::Up,
        "down" => code == KeyCode::Down,
        "left" => code == KeyCode::Left,
        "right" => code == KeyCode::Right,
        "pageup" => code == KeyCode::PageUp,
        "pagedown" => code == KeyCode::PageDown,
        "home" => code == KeyCode::Home,
        "end" => code == KeyCode::End,
        "space" => code == KeyCode::Char(' '),
        s if s.len() == 1 => code == KeyCode::Char(s.chars().next().unwrap()),
        s if s.starts_with('f') => {
            if let Ok(n) = s[1..].parse::<u8>() {
                code == KeyCode::F(n)
            } else {
                false
            }
        }
        _ => false,
    }
}

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct TuiState {
    #[serde(default)]
    pub theme: String,
}

fn state_path() -> PathBuf {
    let base = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join(".wechat-cli").join("tui_state.toml")
}

impl TuiState {
    pub fn load() -> Self {
        let path = state_path();
        if let Ok(content) = std::fs::read_to_string(&path) {
            toml::from_str(&content).unwrap_or_default()
        } else {
            Self::default()
        }
    }

    pub fn save(&self) {
        let path = state_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(content) = toml::to_string(self) {
            let _ = std::fs::write(path, content);
        }
    }
}
