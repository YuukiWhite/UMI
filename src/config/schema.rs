use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotchStyle {
    Attached,
    Floating,
    Glass,
}

impl Default for NotchStyle {
    fn default() -> Self {
        Self::Attached
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpringSpeed {
    Snappy,
    Balanced,
    Calm,
}

impl Default for SpringSpeed {
    fn default() -> Self {
        Self::Balanced
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MascotEyeTint {
    SkyGlint,
    Mint,
    Rose,
    White,
}

impl Default for MascotEyeTint {
    fn default() -> Self {
        Self::SkyGlint
    }
}

impl MascotEyeTint {
    pub fn rgb(self) -> (f64, f64, f64) {
        match self {
            Self::SkyGlint => (0x7D as f64 / 255.0, 0xD3 as f64 / 255.0, 0xFC as f64 / 255.0),
            Self::Mint => (0x34 as f64 / 255.0, 0xD3 as f64 / 255.0, 0x99 as f64 / 255.0),
            Self::Rose => (0xFB as f64 / 255.0, 0x71 as f64 / 255.0, 0x85 as f64 / 255.0),
            Self::White => (1.0, 1.0, 1.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotchPageId {
    Music,
    Focus,
    Prayer,
    Water,
    Shelf,
    Todo,
    Widgets,
    AiLimits,
}

impl NotchPageId {
    pub fn title(self) -> &'static str {
        match self {
            Self::Music => "Music",
            Self::Focus => "Focus Timer",
            Self::Prayer => "Prayer",
            Self::Water => "Water",
            Self::Shelf => "Shelf",
            Self::Todo => "TodoList",
            Self::Widgets => "Widgets",
            Self::AiLimits => "AI Limits",
        }
    }

    pub fn from_cli_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "music" | "media" => Some(Self::Music),
            "focus" | "pomo" | "pomodoro" => Some(Self::Focus),
            "prayer" | "sholat" | "adzan" => Some(Self::Prayer),
            "water" | "hydration" => Some(Self::Water),
            "shelf" | "files" => Some(Self::Shelf),
            "todo" | "tasks" => Some(Self::Todo),
            "widgets" | "widget" => Some(Self::Widgets),
            "limits" | "quota" | "ai_limits" => Some(Self::AiLimits),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub start_at_login: bool,
    pub idle_mascot_eyes: bool,
    pub minimal_notch_mode: bool,
    pub show_header_clock: bool,
    pub hide_in_fullscreen: bool,
    pub volume_hud: bool,
    /// Manual lyrics timing calibration in milliseconds (-5000..=5000). Negative delays lyrics, positive advances them.
    pub lyrics_offset_ms: i32,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            start_at_login: false,
            idle_mascot_eyes: true,
            minimal_notch_mode: false,
            show_header_clock: true,
            hide_in_fullscreen: true,
            volume_hud: true,
            lyrics_offset_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub style: NotchStyle,
    pub scale: f64,
    pub smooth_concave_fillets: bool,
    pub spring_speed: SpringSpeed,
    pub eye_tint: MascotEyeTint,
    pub glass_blur_px: u32,
    pub accent_aura: String,
    pub dim_behind_notch: bool,
    pub display_monitor: Option<String>,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            style: NotchStyle::Attached,
            scale: 1.3,
            smooth_concave_fillets: true,
            spring_speed: SpringSpeed::Balanced,
            eye_tint: MascotEyeTint::SkyGlint,
            glass_blur_px: 24,
            accent_aura: "sky".to_string(),
            dim_behind_notch: false,
            display_monitor: None,
        }
    }
}

/// Deserialize `pages.active` while gracefully dropping removed legacy page IDs (like `"ask_ai"`).
fn deserialize_pages_active<'de, D>(deserializer: D) -> Result<Vec<NotchPageId>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Vec::<String>::deserialize(deserializer)?;
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        if let Some(pid) = NotchPageId::from_cli_name(&item) {
            if !out.contains(&pid) {
                out.push(pid);
            }
        }
    }
    if out.is_empty() {
        Ok(PagesConfig::default().active)
    } else {
        Ok(out)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PagesConfig {
    #[serde(deserialize_with = "deserialize_pages_active")]
    pub active: Vec<NotchPageId>,
}

impl Default for PagesConfig {
    fn default() -> Self {
        Self {
            active: vec![
                NotchPageId::Music,
                NotchPageId::Focus,
                NotchPageId::Prayer,
                NotchPageId::Water,
                NotchPageId::Shelf,
                NotchPageId::Todo,
                NotchPageId::Widgets,
                NotchPageId::AiLimits,
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusConfig {
    pub focus_min: u32,
    pub short_break_min: u32,
    pub long_break_min: u32,
    pub sessions_per_round: u32,
    pub auto_start_next: bool,
}

impl Default for FocusConfig {
    fn default() -> Self {
        Self {
            focus_min: 25,
            short_break_min: 5,
            long_break_min: 15,
            sessions_per_round: 4,
            auto_start_next: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WaterConfig {
    pub daily_goal_ml: u32,
    pub bottle_ml: u32,
    pub reminder_interval_min: u32,
    pub reminder_enabled: bool,
    pub gentle_sound: bool,
}

impl Default for WaterConfig {
    fn default() -> Self {
        Self {
            daily_goal_ml: 1500,
            bottle_ml: 250,
            reminder_interval_min: 60,
            reminder_enabled: true,
            gentle_sound: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaithTradition {
    Islam,
    Kristen,
    Katolik,
    Hindu,
    Buddha,
    Khonghucu,
}

impl Default for FaithTradition {
    fn default() -> Self {
        Self::Islam
    }
}

impl FaithTradition {
    pub const ALL: &'static [Self] = &[
        Self::Islam,
        Self::Kristen,
        Self::Katolik,
        Self::Hindu,
        Self::Buddha,
        Self::Khonghucu,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Islam => "Islam",
            Self::Kristen => "Kristen Protestan",
            Self::Katolik => "Katolik",
            Self::Hindu => "Hindu",
            Self::Buddha => "Buddha",
            Self::Khonghucu => "Khonghucu",
        }
    }

    pub fn pill_label(self) -> &'static str {
        match self {
            Self::Islam => "☾ Islam",
            Self::Kristen => "✝ Kristen",
            Self::Katolik => "✦ Katolik",
            Self::Hindu => "☀ Hindu",
            Self::Buddha => "☸ Buddha",
            Self::Khonghucu => "◈ Khonghucu",
        }
    }

    pub fn notch_header(self) -> (&'static str, &'static str) {
        match self {
            Self::Islam => ("Prayer", "Islam"),
            Self::Kristen => ("Devotion", "Kristen Protestan"),
            Self::Katolik => ("Devotion", "Katolik · Angelus"),
            Self::Hindu => ("Tri Sandhya", "Hindu · Nusantara"),
            Self::Buddha => ("Puja Bakti", "Buddha · Meditasi"),
            Self::Khonghucu => ("Sembahyang", "Khonghucu"),
        }
    }

    pub fn default_slots(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Islam => &[],
            Self::Kristen => &[
                ("Saat Teduh Pagi", "06:00"),
                ("Doa Siang", "12:00"),
                ("Renungan Malam", "21:00"),
            ],
            Self::Katolik => &[
                ("Angelus Pagi", "06:00"),
                ("Angelus Siang", "12:00"),
                ("Angelus Sore", "18:00"),
                ("Kompletorium", "21:00"),
            ],
            Self::Hindu => &[
                ("Pagi (Surya)", "06:00"),
                ("Siang (Madhya)", "12:00"),
                ("Sore (Sandhya)", "18:00"),
            ],
            Self::Buddha => &[
                ("Puja Bakti Pagi", "06:00"),
                ("Meditasi Siang (10m)", "12:30"),
                ("Puja Bakti Malam", "19:30"),
            ],
            Self::Khonghucu => &[
                ("Sembahyang Pagi (Dupa)", "06:00"),
                ("Sembahyang Sore (Renungan)", "18:00"),
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PrayerConfig {
    pub faith: FaithTradition,
    pub auto_location: bool,
    pub city: String,
    pub latitude: f64,
    pub longitude: f64,
    pub method: String,
    pub auto_pause_music: bool,
    pub pre_nudge_min: u32,
    pub show_sun_arc: bool,
    pub show_feast_reminder: bool,
    /// Optional custom HH:MM overrides for non-Islam traditions (same order as default_slots).
    pub custom_slots: Vec<String>,
}

impl Default for PrayerConfig {
    fn default() -> Self {
        Self {
            faith: FaithTradition::Islam,
            auto_location: true,
            city: "Surabaya".to_string(),
            latitude: -7.2914,
            longitude: 112.7960,
            method: "kemenag".to_string(),
            auto_pause_music: true,
            pre_nudge_min: 10,
            show_sun_arc: true,
            show_feast_reminder: true,
            custom_slots: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetKind {
    ThisWeek,
    Battery,
    SystemMonitor,
    Weather,
    NetworkSpeed,
    WorldClock,
    QuickNotes,
    DiskThermal,
}

impl Default for WidgetKind {
    fn default() -> Self {
        Self::ThisWeek
    }
}

impl WidgetKind {
    pub const ALL: &'static [Self] = &[
        Self::ThisWeek,
        Self::Battery,
        Self::SystemMonitor,
        Self::Weather,
        Self::NetworkSpeed,
        Self::WorldClock,
        Self::QuickNotes,
        Self::DiskThermal,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::ThisWeek => "This Week",
            Self::Battery => "Battery & Power",
            Self::SystemMonitor => "System Monitor",
            Self::Weather => "Weather (Cuaca)",
            Self::NetworkSpeed => "Network Speed",
            Self::WorldClock => "World Clock",
            Self::QuickNotes => "Quick Notes",
            Self::DiskThermal => "Disk & Thermal",
        }
    }

    pub fn short_title(self) -> &'static str {
        match self {
            Self::ThisWeek => "Week",
            Self::Battery => "Battery",
            Self::SystemMonitor => "System",
            Self::Weather => "Weather",
            Self::NetworkSpeed => "Network",
            Self::WorldClock => "Clock",
            Self::QuickNotes => "Notes",
            Self::DiskThermal => "Storage",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::ThisWeek => "▦",
            Self::Battery => "⚡",
            Self::SystemMonitor => "▣",
            Self::Weather => "☀",
            Self::NetworkSpeed => "⇅",
            Self::WorldClock => "◷",
            Self::QuickNotes => "✎",
            Self::DiskThermal => "◉",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::ThisWeek => "Kalender 7 hari & task aktif",
            Self::Battery => "UPower ring · status baterai",
            Self::SystemMonitor => "CPU & RAM live via /proc",
            Self::Weather => "Open-Meteo · tanpa API key",
            Self::NetworkSpeed => "↓ Down / ↑ Up · Wi-Fi SSID",
            Self::WorldClock => "3 zona waktu offline (WIB/JST)",
            Self::QuickNotes => "Catatan tempel 3 baris (SQLite)",
            Self::DiskThermal => "SSD / usage & suhu CPU / NVMe",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetsConfig {
    pub left: WidgetKind,
    pub right: WidgetKind,
    pub refresh_secs: u32,
    pub week_starts_monday: bool,
    pub show_todo_calendar: bool,
    /// Up to 3 pinned timezone labels + UTC offset hours.
    pub world_clock_zones: Vec<(String, i32)>,
}

impl Default for WidgetsConfig {
    fn default() -> Self {
        Self {
            left: WidgetKind::ThisWeek,
            right: WidgetKind::Battery,
            refresh_secs: 2,
            week_starts_monday: true,
            show_todo_calendar: true,
            world_clock_zones: vec![
                ("Surabaya (WIB)".to_string(), 7),
                ("Tokyo (JST)".to_string(), 9),
                ("London (UTC)".to_string(), 0),
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    pub low_quota_threshold_pct: u8,
    pub quota_providers: Vec<String>,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            low_quota_threshold_pct: 20,
            quota_providers: vec!["codex".to_string()],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UmiConfig {
    pub general: GeneralConfig,
    pub appearance: AppearanceConfig,
    pub pages: PagesConfig,
    pub focus: FocusConfig,
    pub water: WaterConfig,
    pub prayer: PrayerConfig,
    pub widgets: WidgetsConfig,
    pub ai: AiConfig,
}

impl Default for UmiConfig {
    fn default() -> Self {
        Self {
            general: GeneralConfig::default(),
            appearance: AppearanceConfig::default(),
            pages: PagesConfig::default(),
            focus: FocusConfig::default(),
            water: WaterConfig::default(),
            prayer: PrayerConfig::default(),
            widgets: WidgetsConfig::default(),
            ai: AiConfig::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_config_with_ask_ai_deserializes_cleanly() {
        let legacy_toml = r#"
[pages]
active = ["music", "focus", "ask_ai", "ai_limits"]

[ai]
provider = "gemini"
gemini_model = "gemini-2.5-flash"
low_quota_threshold_pct = 15
quota_providers = ["codex", "claude"]
"#;
        let cfg: UmiConfig = toml::from_str(legacy_toml).expect("legacy config must deserialize");
        assert_eq!(
            cfg.pages.active,
            vec![NotchPageId::Music, NotchPageId::Focus, NotchPageId::AiLimits]
        );
        assert_eq!(cfg.ai.low_quota_threshold_pct, 15);
        assert_eq!(cfg.ai.quota_providers, vec!["codex", "claude"]);
    }
}
