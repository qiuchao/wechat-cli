use crossterm::event::KeyEvent;
use serde_json::Value;

pub enum AppEvent {
    Key(KeyEvent),
    DaemonEvent(String, Value),
    Tick,
    ReconnectTick,
}
