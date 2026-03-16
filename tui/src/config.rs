use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct TuiConfig {
    pub daemon_host: String,
    pub daemon_port: u16,
    pub theme: String,
}

impl Default for TuiConfig {
    fn default() -> Self {
        Self {
            daemon_host: "127.0.0.1".to_string(),
            daemon_port: 8081,
            theme: "dark".to_string(),
        }
    }
}
