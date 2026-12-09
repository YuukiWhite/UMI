use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanTrack {
    pub artist: String,
    /// Cleaned title with meaningful edition/feature tags like `(feat. Kotak)` preserved.
    pub title: String,
    /// Fallback title with `feat./ft.` stripped (used only if full `title` has no synced match on LRCLIB).
    pub base_title: String,
    pub cache_key: String,
}

fn video_noise_brackets_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)[\(\[\{]\s*(official\s*(music\s*)?(video|audio|mv|lyric(s)?(\s*video)?)|lyrics?|audio|mv|hd|4k|hq|visualizer|live(\s+at[^)\]\}]*)?|remaster(ed)?(\s+\d{4})?|full\s+song|prod\.?[^)\]\}]*)\s*[\)\]\}]",
        )
        .expect("valid regex")
    })
}

fn feat_brackets_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)[\(\[\{]\s*(feat\.?|ft\.?|featuring)\s+[^)\]\}]*[\)\]\}]")
            .expect("valid feat bracket regex")
    })
}

fn trailing_pipe_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s*[\|｜]\s*.*$").expect("valid regex"))
}

fn feat_inline_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\s+(feat\.?|ft\.?|featuring)\s+.*$").expect("valid regex"))
}

fn topic_vevo_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(\s*-\s*topic|vevo|\s+official)$").expect("valid regex"))
}

fn multi_space_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s{2,}").expect("valid regex"))
}

fn tidy_title(s: &str) -> String {
    let trimmed = s
        .trim_matches(|c: char| c == '-' || c == '"' || c == '—' || c == '–')
        .trim();
    multi_space_re().replace_all(trimmed, " ").trim().to_string()
}

/// Normalize raw MPRIS2 metadata from Spotify, YouTube, and YouTube Music before LRCLIB lookup.
/// Preserves `(feat. ...)` in `title` and `cache_key` so regional/featured versions
/// (e.g. `Jet Lag (feat. Kotak)` vs French `Jet Lag (feat. Marie-Mai)`) never collide.
pub fn sanitize_track(raw_artist: &str, raw_title: &str) -> CleanTrack {
    let mut artist = topic_vevo_re().replace(raw_artist.trim(), "").trim().to_string();
    let mut title = raw_title.trim().to_string();

    // Strip YouTube / YouTube Music noisy suffixes like "| Official Video"
    title = trailing_pipe_re().replace(&title, "").to_string();
    // Repeatedly strip bracketed video/audio/lyric noise (keep feat./ft. intact!)
    loop {
        let next = video_noise_brackets_re().replace_all(&title, "").to_string();
        if next == title {
            break;
        }
        title = next;
    }

    // If artist is empty or looks like a generic YouTube channel, split "Artist - Song Title"
    let artist_generic = artist.is_empty()
        || artist.eq_ignore_ascii_case("youtube")
        || artist.eq_ignore_ascii_case("youtube music")
        || artist.eq_ignore_ascii_case("various artists")
        || artist.to_ascii_lowercase().contains("lyrics")
        || artist.to_ascii_lowercase().contains("music");

    if let Some((lhs, rhs)) = split_artist_title(&title) {
        if artist_generic || lhs.eq_ignore_ascii_case(&artist) {
            artist = topic_vevo_re().replace(lhs.trim(), "").trim().to_string();
            title = rhs.trim().to_string();
        }
    }

    title = tidy_title(&title);
    artist = multi_space_re().replace_all(&artist, " ").trim().to_string();

    let no_feat_brackets = feat_brackets_re().replace_all(&title, "").to_string();
    let base_title = tidy_title(&feat_inline_re().replace(&no_feat_brackets, ""));

    let cache_key = format!(
        "{}::{}",
        artist.to_ascii_lowercase(),
        title.to_ascii_lowercase()
    );

    CleanTrack {
        artist,
        title,
        base_title,
        cache_key,
    }
}

fn split_artist_title(s: &str) -> Option<(&str, &str)> {
    for sep in [" - ", " – ", " — "] {
        if let Some((l, r)) = s.split_once(sep) {
            if !l.trim().is_empty() && !r.trim().is_empty() {
                return Some((l, r));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_youtube_and_ytm_titles() {
        let yt = sanitize_track(
            "YouTube",
            "NIKI - Lowkey (Official Music Video) [HD] | 88rising",
        );
        assert_eq!(yt.artist, "NIKI");
        assert_eq!(yt.title, "Lowkey");

        let ytm = sanitize_track("Tulus - Topic", "Hati-Hati di Jalan (Official Audio)");
        assert_eq!(ytm.artist, "Tulus");
        assert_eq!(ytm.title, "Hati-Hati di Jalan");

        let spot = sanitize_track("The Weeknd", "Blinding Lights (Remastered 2020)");
        assert_eq!(spot.artist, "The Weeknd");
        assert_eq!(spot.title, "Blinding Lights");

        // Preserve featured artist in title & cache_key, strip only in base_title fallback
        let feat = sanitize_track("Daft Punk", "Get Lucky ft. Pharrell Williams (Official Video)");
        assert_eq!(feat.artist, "Daft Punk");
        assert_eq!(feat.title, "Get Lucky ft. Pharrell Williams");
        assert_eq!(feat.base_title, "Get Lucky");

        let kotak = sanitize_track("Simple Plan", "Jet Lag (feat. Kotak)");
        assert_eq!(kotak.title, "Jet Lag (feat. Kotak)");
        assert_eq!(kotak.base_title, "Jet Lag");
        assert_eq!(kotak.cache_key, "simple plan::jet lag (feat. kotak)");
    }
}
