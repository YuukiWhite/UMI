use crate::lyrics::parser::{parse_lrc, LyricLine};
use crate::lyrics::sanitizer::sanitize_track;
use crate::storage::LocalDb;
use anyhow::Result;
use serde::Deserialize;
use std::collections::HashMap;
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum LyricsFetchOutcome {
    Synced(Vec<LyricLine>),
    Plain(Vec<String>),
    NotFound,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrcLibRecord {
    track_name: Option<String>,
    artist_name: Option<String>,
    album_name: Option<String>,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
    duration: Option<f64>,
}

/// Detect coarse/synthetic AI-generated LRCs (e.g. uniform `.00/.20` timestamps + `[Verse 1]`/`[Chorus]` markers)
/// so we automatically prefer genuine centisecond-accurate LRCLIB records.
pub fn is_synthetic_lrc(lrc: &str) -> bool {
    let mut section_tags = 0usize;
    let mut total_ts = 0usize;
    let mut fine_centisec_ts = 0usize;

    for raw in lrc.lines() {
        let lower = raw.to_ascii_lowercase();
        if lower.contains("[verse")
            || lower.contains("[chorus")
            || lower.contains("[bridge")
            || lower.contains("[pre-chorus")
        {
            section_tags += 1;
        }
    }

    let parsed = parse_lrc(lrc);
    for line in &parsed {
        total_ts += 1;
        // Genuine human/Musixmatch syncs have centisecond variation (ms % 100 != 0)
        if line.time_ms % 100 != 0 {
            fine_centisec_ts += 1;
        }
    }

    if section_tags >= 2 {
        return true;
    }
    if total_ts >= 6 && (fine_centisec_ts as f64 / total_ts as f64) < 0.18 {
        return true;
    }
    false
}

/// Compact normalized fingerprint of the first 2 lyric lines for consensus voting across LRCLIB records.
fn lyric_opening_fingerprint(lrc: &str) -> String {
    parse_lrc(lrc)
        .into_iter()
        .take(2)
        .map(|l| {
            l.text
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
                .to_lowercase()
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn score_candidate(
    rec: &LrcLibRecord,
    target_dur: Option<f64>,
    target_artist: &str,
    target_title: &str,
    target_album: &str,
    consensus: &HashMap<String, usize>,
) -> f64 {
    let mut score = 0.0;

    if let Some(ref synced) = rec.synced_lyrics {
        if is_synthetic_lrc(synced) {
            score += 80.0;
        }
        let lower = synced.to_ascii_lowercase();
        if lower.contains("[verse") || lower.contains("[chorus") {
            score += 25.0;
        }
        let fp = lyric_opening_fingerprint(synced);
        if let Some(&count) = consensus.get(&fp) {
            if count > 1 && !fp.is_empty() {
                // Strongly reward records that agree with the majority of uploads (defeats single mislabeled language uploads)
                score -= ((count - 1).min(5) as f64) * 10.0;
            }
        }
    } else {
        score += 1000.0;
    }

    let dur_diff = match (target_dur, rec.duration) {
        (Some(t), Some(d)) => (t - d).abs(),
        _ => 12.0,
    };
    score += dur_diff;

    if !target_artist.is_empty() {
        if let Some(ref art) = rec.artist_name {
            if art.trim().eq_ignore_ascii_case(target_artist.trim()) {
                score -= 4.0;
            }
        }
    }
    if !target_title.is_empty() {
        if let Some(ref trk) = rec.track_name {
            if trk.trim().eq_ignore_ascii_case(target_title.trim()) {
                score -= 6.0;
            }
        }
    }
    if !target_album.is_empty() {
        if let Some(ref alb) = rec.album_name {
            if alb.trim().eq_ignore_ascii_case(target_album.trim()) {
                score -= 3.0;
            }
        }
    }

    score
}

async fn query_lrclib_for_title(
    client: &reqwest::Client,
    artist: &str,
    title: &str,
    raw_album: &str,
    duration_sec: Option<u64>,
    cache_key: &str,
) -> Vec<LrcLibRecord> {
    let mut candidates = Vec::new();

    if !artist.is_empty() {
        let mut params = vec![
            ("track_name", title.to_string()),
            ("artist_name", artist.to_string()),
        ];
        if !raw_album.trim().is_empty() {
            params.push(("album_name", raw_album.trim().to_string()));
        }
        if let Some(dur) = duration_sec.filter(|&d| d > 5) {
            params.push(("duration", dur.to_string()));
        }
        match client
            .get("https://lrclib.net/api/get")
            .query(&params)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(rec) = resp.json::<LrcLibRecord>().await {
                    if rec.synced_lyrics.is_some() || rec.plain_lyrics.is_some() {
                        candidates.push(rec);
                    }
                }
            }
            Ok(resp) => {
                tracing::debug!("LRCLIB /api/get HTTP {} for {}", resp.status(), cache_key);
            }
            Err(err) => {
                tracing::warn!("LRCLIB /api/get error for {}: {err}", cache_key);
            }
        }
    }

    // Also run targeted /api/search so consensus voting can catch mislabeled or synthetic /api/get entries
    let search_params: Vec<(&str, String)> = if !artist.is_empty() {
        vec![
            ("track_name", title.to_string()),
            ("artist_name", artist.to_string()),
        ]
    } else {
        vec![("q", title.to_string())]
    };
    match client
        .get("https://lrclib.net/api/search")
        .query(&search_params)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(list) = resp.json::<Vec<LrcLibRecord>>().await {
                for r in list {
                    if r.synced_lyrics.is_some() || r.plain_lyrics.is_some() {
                        candidates.push(r);
                    }
                }
            }
        }
        Ok(resp) => {
            tracing::debug!("LRCLIB /api/search HTTP {} for {}", resp.status(), cache_key);
        }
        Err(err) => {
            tracing::warn!("LRCLIB /api/search error for {}: {err}", cache_key);
        }
    }

    candidates
}

pub async fn fetch_lyrics(
    db: Option<&LocalDb>,
    raw_artist: &str,
    raw_title: &str,
    raw_album: &str,
    duration_sec: Option<u64>,
) -> Result<LyricsFetchOutcome> {
    let clean = sanitize_track(raw_artist, raw_title);
    if clean.title.is_empty() {
        return Ok(LyricsFetchOutcome::NotFound);
    }

    // 1. Check local SQLite cache first (upgrade automatically if cached entry was synthetic LRC)
    let mut cached_fallback: Option<LyricsFetchOutcome> = None;
    if let Some(db) = db {
        if let Ok(Some(cached)) = db.get_lyrics(&clean.cache_key) {
            if let Some(synced) = cached.synced_lrc.as_deref() {
                let parsed = parse_lrc(synced);
                if !parsed.is_empty() {
                    if !is_synthetic_lrc(synced) {
                        return Ok(LyricsFetchOutcome::Synced(parsed));
                    }
                    cached_fallback = Some(LyricsFetchOutcome::Synced(parsed));
                }
            } else if let Some(plain) = cached.plain_lyrics.as_deref() {
                let lines: Vec<String> = plain
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
                if !lines.is_empty() {
                    return Ok(LyricsFetchOutcome::Plain(lines));
                }
            }
        }
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("UMI-Dynamic-Island/1.5 (https://github.com/YuukiWhite/UMI)")
        .build()?;

    let target_d = duration_sec.map(|d| d as f64);

    // 2. Primary query using full title (preserves `(feat. Kotak)` etc. for exact language/edition!)
    let mut candidates = query_lrclib_for_title(
        &client,
        &clean.artist,
        &clean.title,
        raw_album,
        duration_sec,
        &clean.cache_key,
    )
    .await;

    // 3. Fallback query stripping `feat./ft.` ONLY if full title yielded zero synced results
    let has_any_synced = candidates.iter().any(|r| r.synced_lyrics.is_some());
    if !has_any_synced && !clean.base_title.is_empty() && clean.base_title != clean.title {
        let fb = query_lrclib_for_title(
            &client,
            &clean.artist,
            &clean.base_title,
            raw_album,
            duration_sec,
            &clean.cache_key,
        )
        .await;
        candidates.extend(fb);
    }

    let mut consensus: HashMap<String, usize> = HashMap::new();
    for c in &candidates {
        if let Some(ref s) = c.synced_lyrics {
            let fp = lyric_opening_fingerprint(s);
            if !fp.is_empty() {
                *consensus.entry(fp).or_insert(0) += 1;
            }
        }
    }

    let best = candidates.into_iter().min_by(|a, b| {
        score_candidate(
            a,
            target_d,
            &clean.artist,
            &clean.title,
            raw_album,
            &consensus,
        )
        .partial_cmp(&score_candidate(
            b,
            target_d,
            &clean.artist,
            &clean.title,
            raw_album,
            &consensus,
        ))
        .unwrap_or(std::cmp::Ordering::Equal)
    });

    if let Some(rec) = best {
        if let Some(db) = db {
            if let Err(err) = db.put_lyrics(
                &clean.cache_key,
                rec.synced_lyrics.as_deref(),
                rec.plain_lyrics.as_deref(),
                duration_sec.map(|d| d as i64),
            ) {
                tracing::warn!("Failed to cache lyrics for {}: {err}", clean.cache_key);
            }
        }
        if let Some(synced) = rec.synced_lyrics.as_deref() {
            let parsed = parse_lrc(synced);
            if !parsed.is_empty() {
                return Ok(LyricsFetchOutcome::Synced(parsed));
            }
        }
        if let Some(plain) = rec.plain_lyrics.as_deref() {
            let lines: Vec<String> = plain
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            if !lines.is_empty() {
                return Ok(LyricsFetchOutcome::Plain(lines));
            }
        }
    }

    if let Some(fb) = cached_fallback {
        return Ok(fb);
    }

    Ok(LyricsFetchOutcome::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_synthetic_ai_lrc_and_prefers_centisecond_sync() {
        let synthetic = "\
[00:09.50][Verse 1]
[00:10.00]Tak seharusnya kita terpisah
[00:14.20]Tak semestinya kita bertengkar
[00:18.40]Karena diriku masih butuh kau
[00:22.60]Maafkanlah sikapku
[00:25.80]Lupakanlah salahku itu
[00:30.40][Verse 2]
[00:30.50]Terlalu bodoh untuk diriku
";
        let accurate = "\
[00:15.82] Tak seharusnya kita terpisah
[00:19.86] Tak semestinya kita bertengkar
[00:23.76] Karena diriku masih butuh kau
[00:30.81] Maafkanlah sikapku, lupakanlah salahku itu
[00:36.54] Terlalu bodoh untuk diriku
[00:40.23] Menahan berat jutaan rindu
";
        assert!(is_synthetic_lrc(synthetic));
        assert!(!is_synthetic_lrc(accurate));

        let empty_consensus = HashMap::new();
        let fake_rec = LrcLibRecord {
            track_name: Some("Bila Kau Tak Disampingku".into()),
            artist_name: Some("Sheila On 7".into()),
            album_name: Some("Kisah Klasik Untuk Masa Depan".into()),
            synced_lyrics: Some(synthetic.into()),
            plain_lyrics: None,
            duration: Some(256.0),
        };
        let real_rec = LrcLibRecord {
            track_name: Some("Bila Kau Tak Disampingku".into()),
            artist_name: Some("Sheila On 7".into()),
            album_name: Some("Sheila On 7 Top Request".into()),
            synced_lyrics: Some(accurate.into()),
            plain_lyrics: None,
            duration: Some(256.0),
        };
        assert!(
            score_candidate(
                &real_rec,
                Some(256.0),
                "Sheila On 7",
                "Bila Kau Tak Disampingku",
                "Kisah Klasik Untuk Masa Depan",
                &empty_consensus,
            ) < score_candidate(
                &fake_rec,
                Some(256.0),
                "Sheila On 7",
                "Bila Kau Tak Disampingku",
                "Kisah Klasik Untuk Masa Depan",
                &empty_consensus,
            )
        );
    }

    #[test]
    fn consensus_beats_mislabeled_french_upload_for_jet_lag_feat_kotak() {
        let french = "[00:15.71]Quel heure est-il où tu es?\n[00:19.87]Un autre avion et tu repars";
        let english = "[00:06.70]Oh-whoa\n[00:10.08]Oh-whoa (so jet-lagged)\n[00:13.93]What time is it where you are?";
        let mut consensus = HashMap::new();
        consensus.insert(lyric_opening_fingerprint(french), 1);
        consensus.insert(lyric_opening_fingerprint(english), 4);

        let fr_rec = LrcLibRecord {
            track_name: Some("Jet Lag (feat. Kotak)".into()),
            artist_name: Some("Simple Plan".into()),
            album_name: Some("Jet Lag (feat. Kotak)".into()),
            synced_lyrics: Some(french.into()),
            plain_lyrics: None,
            duration: Some(202.0),
        };
        let en_rec = LrcLibRecord {
            track_name: Some("Jet Lag (feat. Kotak)".into()),
            artist_name: Some("Simple Plan".into()),
            album_name: Some("Get Your Heart On!".into()),
            synced_lyrics: Some(english.into()),
            plain_lyrics: None,
            duration: Some(202.0),
        };
        assert!(
            score_candidate(&en_rec, Some(202.0), "Simple Plan", "Jet Lag (feat. Kotak)", "Jet Lag (feat. Kotak)", &consensus)
                < score_candidate(&fr_rec, Some(202.0), "Simple Plan", "Jet Lag (feat. Kotak)", "Jet Lag (feat. Kotak)", &consensus)
        );
    }
}
