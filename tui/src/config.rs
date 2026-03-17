use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct TuiConfig {
    pub daemon_host: String,
    pub daemon_port: u16,
    pub theme: String,
    /// 输入框最大显示行数，超出后滚动（默认 20）
    #[serde(default = "default_input_max_lines")]
    pub input_max_lines: usize,
}

fn default_input_max_lines() -> usize {
    20
}

impl Default for TuiConfig {
    fn default() -> Self {
        Self {
            daemon_host: "127.0.0.1".to_string(),
            daemon_port: 8081,
            theme: "dark".to_string(),
            input_max_lines: 20,
        }
    }
}

/// 运行时持久化状态（主题等），存放在 ~/.wechat-cli/tui_state.toml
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
