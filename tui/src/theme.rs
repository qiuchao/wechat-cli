use ratatui::style::Color;

#[derive(Debug, Clone, PartialEq)]
pub enum ThemeKind {
    Dark,
    Light,
    Solarized,
    Nord,
}

impl ThemeKind {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            "solarized" | "solar" => Some(Self::Solarized),
            "nord" => Some(Self::Nord),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::Solarized => "Solarized",
            Self::Nord => "Nord",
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
        Self {
            kind: ThemeKind::Dark,
            bg: Color::Rgb(30, 30, 46),
            fg: Color::Rgb(205, 214, 244),
            border: Color::Rgb(88, 91, 112),
            title: Color::Rgb(137, 180, 250),
            selected_bg: Color::Rgb(69, 71, 90),
            selected_fg: Color::Rgb(205, 214, 244),
            unread_badge: Color::Rgb(243, 139, 168),
            self_msg_bg: Color::Rgb(49, 50, 68),
            other_msg_bg: Color::Rgb(30, 30, 46),
            input_bg: Color::Rgb(49, 50, 68),
            input_fg: Color::Rgb(205, 214, 244),
            status_online: Color::Rgb(166, 227, 161),
            status_offline: Color::Rgb(243, 139, 168),
            dim: Color::Rgb(108, 112, 134),
            timestamp: Color::Rgb(108, 112, 134),
            pinned_bg: Color::Rgb(45, 50, 68),
        }
    }

    pub fn light() -> Self {
        Self {
            kind: ThemeKind::Light,
            bg: Color::Rgb(255, 255, 255),
            fg: Color::Rgb(40, 40, 40),
            border: Color::Rgb(180, 180, 180),
            title: Color::Rgb(30, 100, 200),
            selected_bg: Color::Rgb(220, 230, 245),
            selected_fg: Color::Rgb(40, 40, 40),
            unread_badge: Color::Rgb(220, 50, 50),
            self_msg_bg: Color::Rgb(245, 248, 255),
            other_msg_bg: Color::Rgb(255, 255, 255),
            input_bg: Color::Rgb(248, 248, 248),
            input_fg: Color::Rgb(40, 40, 40),
            status_online: Color::Rgb(50, 160, 80),
            status_offline: Color::Rgb(200, 50, 50),
            dim: Color::Rgb(150, 150, 150),
            timestamp: Color::Rgb(150, 150, 150),
            pinned_bg: Color::Rgb(225, 235, 255),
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
        Self {
            kind: ThemeKind::Nord,
            bg: Color::Rgb(46, 52, 64),
            fg: Color::Rgb(216, 222, 233),
            border: Color::Rgb(67, 76, 94),
            title: Color::Rgb(136, 192, 208),
            selected_bg: Color::Rgb(67, 76, 94),
            selected_fg: Color::Rgb(236, 239, 244),
            unread_badge: Color::Rgb(191, 97, 106),
            self_msg_bg: Color::Rgb(59, 66, 82),
            other_msg_bg: Color::Rgb(46, 52, 64),
            input_bg: Color::Rgb(59, 66, 82),
            input_fg: Color::Rgb(216, 222, 233),
            status_online: Color::Rgb(163, 190, 140),
            status_offline: Color::Rgb(191, 97, 106),
            dim: Color::Rgb(76, 86, 106),
            timestamp: Color::Rgb(76, 86, 106),
            pinned_bg: Color::Rgb(59, 70, 92),
        }
    }

    pub fn from_kind(kind: &ThemeKind) -> Self {
        match kind {
            ThemeKind::Dark => Self::dark(),
            ThemeKind::Light => Self::light(),
            ThemeKind::Solarized => Self::solarized(),
            ThemeKind::Nord => Self::nord(),
        }
    }
}
