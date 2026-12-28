#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    YouTube,
    Twitch,
    Instagram,
    Kick,
    Other,
}

impl Platform {
    pub fn from_url(url: &str) -> Self {
        let lower = url.to_lowercase();
        if lower.contains("youtube.com") || lower.contains("youtu.be") {
            Platform::YouTube
        } else if lower.contains("twitch.tv") {
            Platform::Twitch
        } else if lower.contains("instagram.com") || lower.contains("instagr.am") {
            Platform::Instagram
        } else if lower.contains("kick.com") {
            Platform::Kick
        } else {
            Platform::Other
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Platform::YouTube => "YouTube",
            Platform::Twitch => "Twitch",
            Platform::Instagram => "Instagram",
            Platform::Kick => "Kick",
            Platform::Other => "Web",
        }
    }
}
