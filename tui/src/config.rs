use serde::{Deserialize, Serialize};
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
    /// 输入框最大显示行数，超出后滚动（默认 20）
    #[serde(default = "default_input_max_lines")]
    pub input_max_lines: usize,
}

fn default_daemon_host() -> String { "127.0.0.1".to_string() }
fn default_daemon_port() -> u16 { 8081 }
fn default_theme() -> String { "dark".to_string() }
fn default_input_max_lines() -> usize { 20 }

impl Default for TuiConfig {
    fn default() -> Self {
        Self {
            daemon_host: default_daemon_host(),
            daemon_port: default_daemon_port(),
            theme: default_theme(),
            input_max_lines: default_input_max_lines(),
        }
    }
}

impl TuiConfig {
    /// 从 TOML 配置文件加载，找不到文件时用默认值。
    /// 搜索顺序：
    ///   1. 命令行指定的路径
    ///   2. 可执行文件同目录下的 tui.toml
    ///   3. ~/.wechat-cli/tui.toml
    pub fn load(config_path: Option<&str>) -> Self {
        let candidates: Vec<PathBuf> = {
            let mut v = vec![];
            if let Some(p) = config_path {
                v.push(PathBuf::from(p));
            }
            // 可执行文件同目录
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    v.push(dir.join("tui.toml"));
                }
            }
            // ~/.wechat-cli/tui.toml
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
