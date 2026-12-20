//! Online word-by-word lyrics parsers (LyricsPlus v2 JSON + NetEase YRC).
//! Pure Rust, zero OS dependencies, unit-tested standalone.

use crate::lrc::{LyricLine, LyricWord, Lyrics};
use crate::lrclib::TrackQuery;
use crate::urlenc::encode;
use serde_json::Value;

/// Gap between sung lines that inserts an instrumental dot row.
const GAP_S: f64 = 4.0;

pub const LYRICSPLUS_ENDPOINTS: [&str; 2] = [
    "https://lyricsplus.prjktla.workers.dev/v2/lyrics/get",
    "https://lyricsplus-seven.vercel.app/v2/lyrics/get",
];

/// Build the LyricsPlus v2 query URL for a track.
pub fn lyricsplus_url(base: &str, q: &TrackQuery) -> String {
    let mut url = format!(
        "{base}?title={}&artist={}",
        encode(q.title.trim()),
        encode(q.artist.trim())
    );
    if !q.album.trim().is_empty() {
        url.push_str("&album=");
        url.push_str(&encode(q.album.trim()));
    }
    if q.duration_s > 0 {
        url.push_str(&format!("&duration={}", q.duration_s));
    }
    url.push_str("&source=apple,lyricsplus,musixmatch,spotify,musixmatch-word");
    url
}

/// Parse a LyricsPlus v2 JSON payload into [`Lyrics`].
/// Preserves word/syllable timings when `type == "Word"` (or when lines carry
/// a `syllabus` array with valid timing).
pub fn parse_lyricsplus(json: &str) -> Option<Lyrics> {
    let v: Value = serde_json::from_str(json).ok()?;
    let rows = v.get("lyrics")?.as_array()?;
    if rows.is_empty() {
        return None;
    }

    let doc_type = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
    let mut parsed: Vec<(f64, Option<f64>, String, Vec<LyricWord>)> = Vec::with_capacity(rows.len());

    for row in rows {
        let start_ms = row.get("time").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let dur_ms = row.get("duration").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let start_s = (start_ms / 1000.0).max(0.0);
        let end_s = (dur_ms > 0.0).then_some(start_s + dur_ms / 1000.0);

        let mut text = String::new();
        let mut words = Vec::new();

        if let Some(syllables) = row.get("syllabus").and_then(|s| s.as_array()) {
            if !syllables.is_empty() {
                for syl in syllables {
                    let raw = syl.get("text").and_then(|x| x.as_str()).unwrap_or("");
                    if raw.is_empty() {
                        continue;
                    }
                    let t_ms = syl.get("time").and_then(|x| x.as_f64()).unwrap_or(start_ms);
                    let d_ms = syl.get("duration").and_then(|x| x.as_f64()).unwrap_or(0.0);
                    let ws = (t_ms / 1000.0).max(0.0);
                    let we = if d_ms > 0.0 {
                        ws + d_ms / 1000.0
                    } else {
                        end_s.unwrap_or(ws + 0.35).max(ws)
                    };
                    let byte_start = text.len();
                    text.push_str(raw);
                    let trimmed_end = text.trim_end().len();
                    if trimmed_end > byte_start {
                        words.push(LyricWord {
                            start_s: ws,
                            end_s: we.max(ws),
                            byte_start,
                            byte_end: trimmed_end,
                        });
                    }
                }
            }
        }

        if text.trim().is_empty() {
            let fallback = row.get("text").and_then(|x| x.as_str()).unwrap_or("").trim();
            if fallback.is_empty() {
                continue;
            }
            text = fallback.to_string();
            words.clear();
        } else {
            let leading = text.len() - text.trim_start().len();
            let trimmed = text.trim().to_string();
            if leading > 0 {
                for w in &mut words {
                    w.byte_start = w.byte_start.saturating_sub(leading).min(trimmed.len());
                    w.byte_end = w.byte_end.saturating_sub(leading).min(trimmed.len());
                }
                words.retain(|w| w.byte_end > w.byte_start);
            }
            text = trimmed;
        }

        if doc_type.eq_ignore_ascii_case("Line") {
            words.clear();
        }
        parsed.push((start_s, end_s, text, words));
    }

    if parsed.is_empty() {
        return None;
    }

    let is_plain = doc_type.eq_ignore_ascii_case("Plain");
    if is_plain {
        return Some(Lyrics {
            lines: parsed
                .into_iter()
                .map(|(_, _, text, _)| LyricLine::simple(0.0, text))
                .collect(),
            synced: false,
        });
    }

    parsed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut lines = Vec::with_capacity(parsed.len());
    for i in 0..parsed.len() {
        let (start_s, end_s, text, words) = &parsed[i];
        lines.push(LyricLine {
            time_s: *start_s,
            end_s: *end_s,
            text: text.clone(),
            words: words.clone(),
        });
        if let (Some(end), Some((next_start, _, _, _))) = (*end_s, parsed.get(i + 1)) {
            if next_start - end >= GAP_S {
                lines.push(LyricLine::simple(end, String::new()));
            }
        }
    }
    Some(Lyrics { lines, synced: true })
}

/// Parse NetEase YRC word-timed lyrics: `[line_ms,dur_ms](word_ms,dur_ms,0)word...`
pub fn parse_yrc(src: &str) -> Option<Lyrics> {
    let mut parsed: Vec<(f64, Option<f64>, String, Vec<LyricWord>)> = Vec::new();
    for raw in src.lines() {
        let line = raw.trim();
        let Some(rest) = line.strip_prefix('[') else { continue };
        let Some(close) = rest.find(']') else { continue };
        let header = &rest[..close];
        let mut parts = header.split(',');
        let line_ms: f64 = parts.next()?.trim().parse().ok()?;
        let line_dur: f64 = parts.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0.0);
        let mut body = &rest[close + 1..];

        let mut text = String::new();
        let mut words = Vec::new();
        while let Some(paren_open) = body.find('(') {
            if paren_open > 0 {
                text.push_str(&body[..paren_open]);
            }
            let after_open = &body[paren_open + 1..];
            let Some(paren_close) = after_open.find(')') else { break };
            let meta = &after_open[..paren_close];
            let mut mp = meta.split(',');
            let w_ms: Option<f64> = mp.next().and_then(|s| s.trim().parse().ok());
            let w_dur: f64 = mp.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0.0);
            body = &after_open[paren_close + 1..];
            let next_open = body.find('(').unwrap_or(body.len());
            let token = &body[..next_open];
            body = &body[next_open..];
            if !token.is_empty() {
                let byte_start = text.len();
                text.push_str(token);
                let byte_end = text.trim_end().len();
                if let Some(ws_ms) = w_ms {
                    if byte_end > byte_start {
                        let ws = (ws_ms / 1000.0).max(0.0);
                        let we = (ws + (w_dur.max(0.0)) / 1000.0).max(ws);
                        words.push(LyricWord {
                            start_s: ws,
                            end_s: we,
                            byte_start,
                            byte_end,
                        });
                    }
                }
            }
        }
        if !body.is_empty() {
            text.push_str(body);
        }
        let leading = text.len() - text.trim_start().len();
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            continue;
        }
        if leading > 0 {
            for w in &mut words {
                w.byte_start = w.byte_start.saturating_sub(leading).min(trimmed.len());
                w.byte_end = w.byte_end.saturating_sub(leading).min(trimmed.len());
            }
            words.retain(|w| w.byte_end > w.byte_start);
        }
        let start_s = (line_ms / 1000.0).max(0.0);
        let end_s = (line_dur > 0.0).then_some(start_s + line_dur / 1000.0);
        parsed.push((start_s, end_s, trimmed, words));
    }

    if parsed.is_empty() {
        return None;
    }
    parsed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut lines = Vec::with_capacity(parsed.len());
    for i in 0..parsed.len() {
        let (start_s, end_s, text, words) = &parsed[i];
        lines.push(LyricLine {
            time_s: *start_s,
            end_s: *end_s,
            text: text.clone(),
            words: words.clone(),
        });
        if let (Some(end), Some((next_start, _, _, _))) = (*end_s, parsed.get(i + 1)) {
            if next_start - end >= GAP_S {
                lines.push(LyricLine::simple(end, String::new()));
            }
        }
    }
    Some(Lyrics { lines, synced: true })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lyricsplus_word_json_and_syllables() {
        let json = r#"{
            "type": "Word",
            "lyrics": [
                {
                    "time": 1000,
                    "duration": 2000,
                    "text": "Hello world",
                    "syllabus": [
                        { "time": 1000, "duration": 600, "text": "Hel" },
                        { "time": 1600, "duration": 400, "text": "lo " },
                        { "time": 2000, "duration": 1000, "text": "world" }
                    ]
                },
                {
                    "time": 9000,
                    "duration": 1500,
                    "text": "After gap",
                    "syllabus": [
                        { "time": 9000, "duration": 700, "text": "After " },
                        { "time": 9700, "duration": 800, "text": "gap" }
                    ]
                }
            ]
        }"#;
        let l = parse_lyricsplus(json).unwrap();
        assert!(l.synced);
        assert!(l.has_word_timings());
        assert_eq!(l.lines.len(), 3); // line 0, blank gap row, line 1
        assert_eq!(l.lines[0].text, "Hello world");
        assert_eq!(l.lines[0].words.len(), 3);
        let w0 = &l.lines[0].words[0];
        assert_eq!(&l.lines[0].text[w0.byte_start..w0.byte_end], "Hel");
        assert!((w0.start_s - 1.0).abs() < 1e-6);
        assert!((w0.end_s - 1.6).abs() < 1e-6);
        let w2 = &l.lines[0].words[2];
        assert_eq!(&l.lines[0].text[w2.byte_start..w2.byte_end], "world");
        assert_eq!(l.lines[1].text, "");
        assert_eq!(l.lines[2].text, "After gap");
    }

    #[test]
    fn parses_lyricsplus_line_fallback_and_rejects_bad_json() {
        let json = r#"{"type":"Line","lyrics":[{"time":2000,"duration":1500,"text":"Only line"}]}"#;
        let l = parse_lyricsplus(json).unwrap();
        assert!(l.synced);
        assert!(!l.has_word_timings());
        assert_eq!(l.lines[0].text, "Only line");
        assert!(parse_lyricsplus("{bad").is_none());
        assert!(parse_lyricsplus(r#"{"lyrics":[]}"#).is_none());
    }

    #[test]
    fn parses_netease_yrc_words() {
        let yrc = "[1000,2500](1000,500,0)Paper (1500,800,0)boats (2300,1200,0)drift\n";
        let l = parse_yrc(yrc).unwrap();
        assert!(l.synced);
        assert!(l.has_word_timings());
        assert_eq!(l.lines[0].text, "Paper boats drift");
        assert_eq!(l.lines[0].words.len(), 3);
        assert_eq!(&l.lines[0].text[l.lines[0].words[1].byte_start..l.lines[0].words[1].byte_end], "boats");
    }
}
