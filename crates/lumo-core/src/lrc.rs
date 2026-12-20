//! LRC (timed lyrics) parsing, enhanced word-by-word timings, and lookup.
//!
//! Supports `[mm:ss.xx]`, `[mm:ss.xxx]`, `[mm:ss:xx]`, `[mm:ss]`, several
//! timestamps on one line, `[offset:±ms]`, inline enhanced-LRC word timings
//! (`<mm:ss.xx>` / `<mm:ss.xxx>`), and ignores metadata tags (`[ar:…]`,
//! `[ti:…]`, …).

/// Timing for a single word or syllable inside a [`LyricLine`].
/// Byte offsets index directly into [`LyricLine::text`].
#[derive(Clone, Debug, PartialEq)]
pub struct LyricWord {
    pub start_s: f64,
    pub end_s: f64,
    pub byte_start: usize,
    pub byte_end: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LyricLine {
    pub time_s: f64,
    /// Optional explicit end time (from TTML `<p end=…>`, LyricsPlus, YRC, or trailing LRC stamp).
    pub end_s: Option<f64>,
    pub text: String,
    /// Optional word/syllable timings sorted by `start_s`.
    pub words: Vec<LyricWord>,
}

impl LyricLine {
    /// Construct a line without an explicit end time or word timings.
    pub fn simple(time_s: f64, text: String) -> Self {
        Self { time_s, end_s: None, text, words: Vec::new() }
    }

    pub fn has_words(&self) -> bool {
        !self.words.is_empty()
    }

    /// Progress 0..=1 through word `i` at vocal time `t`.
    pub fn word_progress(&self, i: usize, t: f64) -> f32 {
        let Some(w) = self.words.get(i) else { return 0.0 };
        if t >= w.end_s {
            return 1.0;
        }
        if t <= w.start_s {
            return 0.0;
        }
        let span = (w.end_s - w.start_s).max(0.03);
        ((t - w.start_s) / span).clamp(0.0, 1.0) as f32
    }

    /// Whether a word-by-word sweep is actively advancing on this line at `t`.
    pub fn is_sweeping(&self, t: f64) -> bool {
        if self.words.is_empty() {
            return false;
        }
        let first = self.words[0].start_s;
        let last = self.words.last().map_or(first, |w| w.end_s);
        t >= first - 0.05 && t <= last + 0.05
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<LyricLine>,
    /// `true` when lines carry real timestamps.
    pub synced: bool,
}

impl Lyrics {
    /// Unsynced lyrics from plain text (one line per row, all at t=0).
    pub fn plain(text: &str) -> Lyrics {
        let lines = text
            .lines()
            .map(|l| LyricLine::simple(0.0, l.trim().to_string()))
            .collect();
        Lyrics { lines, synced: false }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|l| l.text.trim().is_empty())
    }

    /// Number of lines with text (blank stanza breaks don't count).
    pub fn text_lines(&self) -> usize {
        self.lines.iter().filter(|l| !l.text.trim().is_empty()).count()
    }

    /// `true` when synced and at least one line carries word/syllable timings.
    pub fn has_word_timings(&self) -> bool {
        self.synced && self.lines.iter().any(|l| !l.words.is_empty())
    }

    /// Index of the line active at `t` seconds: the last line whose time is
    /// `<= t`. `None` before the first line or for unsynced lyrics.
    pub fn line_index_at(&self, t: f64) -> Option<usize> {
        if !self.synced || self.lines.is_empty() {
            return None;
        }
        let idx = self.lines.partition_point(|l| l.time_s <= t);
        if idx == 0 {
            None
        } else {
            Some(idx - 1)
        }
    }

    /// Progress 0..=1 through line `i` at time `t` (used for smooth scrolling).
    pub fn line_progress(&self, i: usize, t: f64) -> f32 {
        let Some(line) = self.lines.get(i) else { return 0.0 };
        let next = self.lines.get(i + 1).map(|l| l.time_s).unwrap_or(line.time_s + 4.0);
        let span = (next - line.time_s).max(0.05);
        ((t - line.time_s) / span).clamp(0.0, 1.0) as f32
    }

    /// Serialize to LRC, preserving word/syllable timings as enhanced LRC
    /// (`[mm:ss.mmm]<mm:ss.mmm>word...<end>`) whenever present.
    pub fn to_enhanced_lrc(&self) -> String {
        let mut out = String::new();
        for (i, line) in self.lines.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            if self.synced {
                out.push('[');
                push_stamp(&mut out, line.time_s);
                out.push(']');
            }
            if self.synced && !line.words.is_empty() && !line.text.is_empty() {
                let mut cursor = 0usize;
                for w in &line.words {
                    let bs = w.byte_start.clamp(cursor, line.text.len());
                    let be = w.byte_end.clamp(bs, line.text.len());
                    if !line.text.is_char_boundary(bs) || !line.text.is_char_boundary(be) {
                        continue;
                    }
                    if bs > cursor {
                        out.push_str(&line.text[cursor..bs]);
                    }
                    out.push('<');
                    push_stamp(&mut out, w.start_s);
                    out.push('>');
                    out.push_str(&line.text[bs..be]);
                    cursor = be;
                }
                if cursor < line.text.len() {
                    out.push_str(&line.text[cursor..]);
                }
                if let Some(last) = line.words.last() {
                    let end = line.end_s.unwrap_or(last.end_s).max(last.end_s);
                    if end > last.start_s {
                        out.push('<');
                        push_stamp(&mut out, end);
                        out.push('>');
                    }
                }
            } else {
                out.push_str(&line.text);
            }
        }
        out
    }
}

fn push_stamp(out: &mut String, t: f64) {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    use std::fmt::Write;
    let _ = write!(out, "{:02}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000);
}

/// Parse LRC text (standard or enhanced word-timed). Lines without timestamps
/// are ignored when at least one timestamped line exists; otherwise the text
/// is treated as plain lyrics.
pub fn parse_lrc(src: &str) -> Lyrics {
    let mut offset_ms: f64 = 0.0;
    let mut out: Vec<LyricLine> = Vec::new();
    let mut plain_rows: Vec<String> = Vec::new();

    for raw in src.lines() {
        let mut rest = raw.trim_start_matches('\u{feff}').trim();
        let mut stamps: Vec<f64> = Vec::new();
        let mut is_tag = false;
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let inner = &stripped[..end];
            if let Some(t) = parse_stamp(inner) {
                stamps.push(t);
            } else if let Some((key, val)) = inner.split_once(':') {
                is_tag = true;
                if key.trim().eq_ignore_ascii_case("offset") {
                    offset_ms = val.trim().parse::<f64>().unwrap_or(0.0);
                }
            } else {
                break;
            }
            rest = stripped[end + 1..].trim_start();
        }
        if stamps.is_empty() {
            if !is_tag {
                plain_rows.push(rest.to_string());
            }
            continue;
        }
        let (text, words, explicit_end) = parse_word_timings(rest, stamps[0]);
        let single = stamps.len() == 1;
        for t in stamps {
            if single {
                out.push(LyricLine {
                    time_s: t,
                    end_s: explicit_end,
                    text: text.clone(),
                    words: words.clone(),
                });
            } else {
                out.push(LyricLine::simple(t, text.clone()));
            }
        }
    }

    if out.is_empty() {
        return Lyrics::plain(&plain_rows.join("\n"));
    }
    // Positive offset means lyrics appear earlier (LRC convention).
    let shift = offset_ms / 1000.0;
    for l in &mut out {
        l.time_s = (l.time_s - shift).max(0.0);
        if let Some(end) = l.end_s.as_mut() {
            *end = (*end - shift).max(l.time_s);
        }
        for w in &mut l.words {
            w.start_s = (w.start_s - shift).max(0.0);
            w.end_s = (w.end_s - shift).max(w.start_s);
        }
    }
    out.sort_by(|a, b| a.time_s.partial_cmp(&b.time_s).unwrap_or(std::cmp::Ordering::Equal));

    // Fill missing end times for the last word of each line using the next line's start.
    let len = out.len();
    for i in 0..len {
        let next_start = out.get(i + 1).map(|l| l.time_s);
        let line = &mut out[i];
        if let Some(last) = line.words.last_mut() {
            if last.end_s <= last.start_s {
                let fallback = line
                    .end_s
                    .or(next_start)
                    .unwrap_or(last.start_s + 0.5)
                    .max(last.start_s + 0.05);
                last.end_s = fallback;
            }
        }
    }
    Lyrics { lines: out, synced: true }
}

/// `mm:ss`, `mm:ss.xx`, `mm:ss.xxx`, `mm:ss:xx` → seconds.
fn parse_stamp(s: &str) -> Option<f64> {
    let s = s.trim();
    let (min, rest) = s.split_once(':')?;
    let min: u32 = min.trim().parse().ok()?;
    let (sec, frac) = match rest.find(['.', ':']) {
        Some(i) => (&rest[..i], Some(&rest[i + 1..])),
        None => (rest, None),
    };
    if sec.is_empty() || !sec.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let sec: u32 = sec.parse().ok()?;
    let frac_s = match frac {
        Some(f) if !f.is_empty() => {
            if !f.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let v: f64 = f.parse().ok()?;
            v / 10f64.powi(f.len() as i32)
        }
        _ => 0.0,
    };
    Some(min as f64 * 60.0 + sec as f64 + frac_s)
}

/// Parse enhanced-LRC inline word timings like `<00:12.34>word`.
/// Returns `(trimmed_text, words, optional_trailing_end_s)`.
fn parse_word_timings(s: &str, line_start: f64) -> (String, Vec<LyricWord>, Option<f64>) {
    let mut text = String::with_capacity(s.len());
    let mut segments: Vec<(f64, usize, usize)> = Vec::new();
    let mut has_inline = false;
    let mut current_time: Option<f64> = None;
    let mut current_start = 0usize;
    let mut trailing_end: Option<f64> = None;

    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '<' {
            let mut buf = String::new();
            let mut closed = false;
            for d in chars.by_ref() {
                if d == '>' {
                    closed = true;
                    break;
                }
                buf.push(d);
            }
            if closed {
                if let Some(t) = parse_stamp(&buf) {
                    has_inline = true;
                    let end = text.trim_end().len();
                    if let Some(ct) = current_time {
                        if end > current_start {
                            segments.push((ct, current_start, end));
                        }
                    } else if end > 0 {
                        // Text appeared before the first `<stamp>` tag: time it from the line start.
                        segments.push((line_start, 0, end));
                    }
                    current_time = Some(t);
                    current_start = text.len();
                    trailing_end = Some(t);
                    continue;
                }
            }
            text.push('<');
            text.push_str(&buf);
            if closed {
                text.push('>');
            }
        } else {
            text.push(c);
        }
    }

    let leading = text.len() - text.trim_start().len();
    let raw_end = text.trim_end().len();
    if has_inline {
        if let Some(ct) = current_time {
            if raw_end > current_start {
                segments.push((ct, current_start, raw_end));
                trailing_end = None;
            }
        }
    }

    let trimmed = text.trim().to_string();
    if !has_inline || segments.is_empty() || trimmed.is_empty() {
        return (trimmed, Vec::new(), None);
    }

    let mut words = Vec::with_capacity(segments.len());
    for (i, (ws, bs, be)) in segments.iter().enumerate() {
        let mut s_off = bs.saturating_sub(leading).min(trimmed.len());
        let e_off = be.saturating_sub(leading).min(trimmed.len());
        // Skip leading whitespace inside this word's slice.
        if let Some(slice) = trimmed.get(s_off..e_off) {
            let lead_ws = slice.len() - slice.trim_start().len();
            s_off += lead_ws;
        }
        if e_off <= s_off || !trimmed.is_char_boundary(s_off) || !trimmed.is_char_boundary(e_off) {
            continue;
        }
        let end_s = segments
            .get(i + 1)
            .map(|(next_s, _, _)| (*next_s).max(*ws))
            .or(trailing_end.map(|te| te.max(*ws)))
            .unwrap_or(*ws);
        words.push(LyricWord {
            start_s: *ws,
            end_s,
            byte_start: s_off,
            byte_end: e_off,
        });
    }
    (trimmed, words, trailing_end)
}

/// Remove enhanced-LRC word timings like `<00:12.34>`.
#[cfg(test)]
fn strip_word_timings(s: &str) -> String {
    parse_word_timings(s, 0.0).0
}

#[cfg(test)]
mod tests {
    use super::*;

    // Test fixtures are original placeholder text, not real song lyrics.
    const SAMPLE: &str = "[ti:Test]\n[ar:Nobody]\n[00:01.00]first line\n[00:05.50][00:20.00]repeat line\n[00:10.250]third <00:10.50>word <00:11.00>timed\n[00:15:00]colon fraction\nno stamp here\n";

    #[test]
    fn parses_multiple_formats() {
        let l = parse_lrc(SAMPLE);
        assert!(l.synced);
        assert!(l.has_word_timings());
        let times: Vec<f64> = l.lines.iter().map(|x| x.time_s).collect();
        assert_eq!(times, vec![1.0, 5.5, 10.25, 15.0, 20.0]);
        assert_eq!(l.lines[2].text, "third word timed");
        assert_eq!(l.lines[1].text, "repeat line");
        assert_eq!(l.lines[4].text, "repeat line");

        let w = &l.lines[2].words;
        assert_eq!(w.len(), 3);
        assert_eq!(&l.lines[2].text[w[0].byte_start..w[0].byte_end], "third");
        assert_eq!(&l.lines[2].text[w[1].byte_start..w[1].byte_end], "word");
        assert_eq!(&l.lines[2].text[w[2].byte_start..w[2].byte_end], "timed");
        assert!((w[0].start_s - 10.25).abs() < 1e-6);
        assert!((w[0].end_s - 10.50).abs() < 1e-6);
        assert!((w[1].start_s - 10.50).abs() < 1e-6);
        assert!((w[1].end_s - 11.00).abs() < 1e-6);
        assert!((w[2].start_s - 11.00).abs() < 1e-6);
        assert!((w[2].end_s - 15.00).abs() < 1e-6);
    }

    #[test]
    fn index_lookup() {
        let l = parse_lrc(SAMPLE);
        assert_eq!(l.line_index_at(0.5), None);
        assert_eq!(l.line_index_at(1.0), Some(0));
        assert_eq!(l.line_index_at(7.0), Some(1));
        assert_eq!(l.line_index_at(999.0), Some(4));
        let p = l.line_progress(0, 3.25);
        assert!((p - 0.5).abs() < 1e-6);
    }

    #[test]
    fn offset_applies_to_lines_and_words() {
        let l = parse_lrc("[offset:+500]\n[00:02.00]<00:02.00>a <00:02.60>b<00:03.20>\n");
        assert!((l.lines[0].time_s - 1.5).abs() < 1e-9);
        assert!((l.lines[0].words[0].start_s - 1.5).abs() < 1e-9);
        assert!((l.lines[0].words[0].end_s - 2.1).abs() < 1e-9);
        assert!((l.lines[0].words[1].start_s - 2.1).abs() < 1e-9);
        assert!((l.lines[0].words[1].end_s - 2.7).abs() < 1e-9);
    }

    #[test]
    fn enhanced_lrc_roundtrip() {
        let src = "[00:01.000]<00:01.000>Paper <00:01.500>boats <00:02.100>drift<00:02.800>\n[00:04.000]plain line";
        let l = parse_lrc(src);
        let emitted = l.to_enhanced_lrc();
        let back = parse_lrc(&emitted);
        assert!(back.has_word_timings());
        assert_eq!(back.lines[0].text, "Paper boats drift");
        assert_eq!(back.lines[0].words.len(), 3);
        assert!((back.lines[0].words[1].start_s - 1.5).abs() < 1e-3);
        assert!((back.lines[0].words[2].end_s - 2.8).abs() < 1e-3);
        assert_eq!(back.lines[1].text, "plain line");
        assert!(back.lines[1].words.is_empty());
    }

    #[test]
    fn plain_text_fallback() {
        let l = parse_lrc("hello\nworld\n");
        assert!(!l.synced);
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.line_index_at(5.0), None);
    }

    #[test]
    fn rejects_bad_stamps() {
        assert_eq!(parse_stamp("ab:cd"), None);
        assert_eq!(parse_stamp("01:2x"), None);
        assert_eq!(parse_stamp("01:02"), Some(62.0));
    }

    #[test]
    fn keeps_non_timing_angle_brackets() {
        assert_eq!(strip_word_timings("a <b> c"), "a <b> c");
    }
}
