use ratatui::style::Color;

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
}

impl Theme {
    pub fn dark() -> Self {
        Self {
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
        }
    }
}
