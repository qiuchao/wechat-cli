use ratatui::style::Color;
use crate::config::{CustomThemeConfig, parse_color};

#[derive(Debug, Clone, PartialEq)]
pub enum ThemeKind {
    Dark,
    Light,
    Solarized,
    Nord,
    Custom,
}

impl ThemeKind {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            "solarized" | "solar" => Some(Self::Solarized),
            "nord" => Some(Self::Nord),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::Solarized => "Solarized",
            Self::Nord => "Nord",
            Self::Custom => "Custom",
        }
    }
}

pub struct Theme {
    pub bg: Color,
    pub fg: Color,
    pub border: Color,
    pub title: Color,
    pub selected_bg: Color,
    pub selected_fg: Color,
    pub unread_badge: Color,
    pub self_msg_bg: Color,
    pub other_msg_bg: Color,
    pub input_bg: Color,
    pub input_fg: Color,
    pub status_online: Color,
    pub status_offline: Color,
    pub dim: Color,
    pub timestamp: Color,
    pub pinned_bg: Color,
    pub kind: ThemeKind,
}

impl Theme {
    pub fn dark() -> Self {
        // 深色主题：以深蓝黑为底，选中用明显蓝色，确保各层级对比度清晰
        Self {
            kind: ThemeKind::Dark,
            bg:           Color::Rgb(22,  22,  34 ),  // 深蓝黑底色
            fg:           Color::Rgb(218, 220, 236),  // 近白带冷色调
            border:       Color::Rgb(65,  68,  90 ),  // 可见边框
            title:        Color::Rgb(100, 180, 255),  // 亮蓝标题/高亮
            selected_bg:  Color::Rgb(38,  82,  152),  // 明显蓝色选中——与底色色相差异大
            selected_fg:  Color::Rgb(255, 255, 255),
            unread_badge: Color::Rgb(240, 80,  95 ),  // 红色徽标
            self_msg_bg:  Color::Rgb(32,  32,  50 ),
            other_msg_bg: Color::Rgb(22,  22,  34 ),
            input_bg:     Color::Rgb(32,  32,  50 ),
            input_fg:     Color::Rgb(218, 220, 236),
            status_online:  Color::Rgb(100, 210, 120),
            status_offline: Color::Rgb(240, 80,  95 ),
            dim:       Color::Rgb(108, 114, 142),     // 次要文字，明显可读
            timestamp: Color::Rgb(108, 114, 142),
            pinned_bg: Color::Rgb(40,  46,  75 ),     // 置顶：明显比底色更蓝
        }
    }

    pub fn light() -> Self {
        // 浅色主题：纯白底，深色文字，选中用明显蓝色块
        Self {
            kind: ThemeKind::Light,
            bg:           Color::Rgb(250, 250, 255),  // 近白底色
            fg:           Color::Rgb(28,  32,  50 ),  // 近黑冷色文字
            border:       Color::Rgb(172, 178, 205),  // 浅灰边框
            title:        Color::Rgb(35,  95,  205),  // 深蓝标题
            selected_bg:  Color::Rgb(178, 212, 255),  // 明显蓝色选中
            selected_fg:  Color::Rgb(20,  28,  50 ),
            unread_badge: Color::Rgb(205, 38,  55 ),  // 红色徽标
            self_msg_bg:  Color::Rgb(240, 244, 255),
            other_msg_bg: Color::Rgb(250, 250, 255),
            input_bg:     Color::Rgb(240, 242, 252),
            input_fg:     Color::Rgb(28,  32,  50 ),
            status_online:  Color::Rgb(35,  150, 65 ),
            status_offline: Color::Rgb(200, 38,  50 ),
            dim:       Color::Rgb(118, 126, 155),     // 次要文字，对比度 ≥ 3.5:1
            timestamp: Color::Rgb(118, 126, 155),
            pinned_bg: Color::Rgb(220, 232, 255),     // 淡蓝置顶，明显区别于白底
        }
    }

    pub fn solarized() -> Self {
        Self {
            kind: ThemeKind::Solarized,
            bg: Color::Rgb(0, 43, 54),
            fg: Color::Rgb(131, 148, 150),
            border: Color::Rgb(7, 54, 66),
            title: Color::Rgb(38, 139, 210),
            selected_bg: Color::Rgb(7, 54, 66),
            selected_fg: Color::Rgb(147, 161, 161),
            unread_badge: Color::Rgb(211, 54, 130),
            self_msg_bg: Color::Rgb(7, 54, 66),
            other_msg_bg: Color::Rgb(0, 43, 54),
            input_bg: Color::Rgb(7, 54, 66),
            input_fg: Color::Rgb(147, 161, 161),
            status_online: Color::Rgb(133, 153, 0),
            status_offline: Color::Rgb(220, 50, 47),
            dim: Color::Rgb(88, 110, 117),
            timestamp: Color::Rgb(88, 110, 117),
            pinned_bg: Color::Rgb(7, 64, 76),
        }
    }

    pub fn nord() -> Self {
        // Nord 调色板，修正关键对比度问题：
        //   原 selected_bg == border（完全一样），dim 与 bg 相差极小
        Self {
            kind: ThemeKind::Nord,
            bg:           Color::Rgb(46,  52,  64 ),  // Nord Polar Night #2E3440
            fg:           Color::Rgb(236, 239, 244),  // Nord Snow Storm #ECEFF4（最亮雪）
            border:       Color::Rgb(76,  86,  106),  // Nord Polar Night #4C566A
            title:        Color::Rgb(136, 192, 208),  // Nord Frost #88C0D0
            selected_bg:  Color::Rgb(94,  129, 172),  // Nord Frost #5E81AC——明显蓝色选中
            selected_fg:  Color::Rgb(236, 239, 244),
            unread_badge: Color::Rgb(191, 97,  106),  // Nord Aurora Red
            self_msg_bg:  Color::Rgb(59,  66,  82 ),
            other_msg_bg: Color::Rgb(46,  52,  64 ),
            input_bg:     Color::Rgb(59,  66,  82 ),
            input_fg:     Color::Rgb(236, 239, 244),
            status_online:  Color::Rgb(163, 190, 140), // Nord Aurora Green
            status_offline: Color::Rgb(191, 97,  106),
            dim:       Color::Rgb(118, 132, 160),     // 比原 (76,86,106) 亮很多，明显可读
            timestamp: Color::Rgb(118, 132, 160),
            pinned_bg: Color::Rgb(67,  80,  108),     // 比 bg 更蓝，置顶明显区分
        }
    }

    pub fn from_kind(kind: &ThemeKind) -> Self {
        match kind {
            ThemeKind::Dark => Self::dark(),
            ThemeKind::Light => Self::light(),
            ThemeKind::Solarized => Self::solarized(),
            ThemeKind::Nord => Self::nord(),
            ThemeKind::Custom => Self::dark(),
        }
    }

    /// Apply custom overrides from TOML config on top of a base theme.
    pub fn apply_custom(&mut self, custom: &CustomThemeConfig) {
        self.kind = ThemeKind::Custom;
        if let Some(ref c) = custom.bg { if let Some(v) = parse_color(c) { self.bg = v; } }
        if let Some(ref c) = custom.fg { if let Some(v) = parse_color(c) { self.fg = v; } }
        if let Some(ref c) = custom.border { if let Some(v) = parse_color(c) { self.border = v; } }
        if let Some(ref c) = custom.title { if let Some(v) = parse_color(c) { self.title = v; } }
        if let Some(ref c) = custom.selected_bg { if let Some(v) = parse_color(c) { self.selected_bg = v; } }
        if let Some(ref c) = custom.unread_badge { if let Some(v) = parse_color(c) { self.unread_badge = v; } }
        if let Some(ref c) = custom.input_bg { if let Some(v) = parse_color(c) { self.input_bg = v; } }
        if let Some(ref c) = custom.input_fg { if let Some(v) = parse_color(c) { self.input_fg = v; } }
        if let Some(ref c) = custom.status_online { if let Some(v) = parse_color(c) { self.status_online = v; } }
        if let Some(ref c) = custom.status_offline { if let Some(v) = parse_color(c) { self.status_offline = v; } }
        if let Some(ref c) = custom.dim { if let Some(v) = parse_color(c) { self.dim = v; } }
        if let Some(ref c) = custom.timestamp { if let Some(v) = parse_color(c) { self.timestamp = v; } }
        if let Some(ref c) = custom.pinned_bg { if let Some(v) = parse_color(c) { self.pinned_bg = v; } }
    }
}
