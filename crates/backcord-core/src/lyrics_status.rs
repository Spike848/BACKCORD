//! Spotify Lyrics Status's reading: a song's words with their times, as
//! lrclib.net gives them (LRC: a line each, its time before it), and the
//! line sung at a point of the song. lrclib is asked for the song by its
//! title, artist and length alone, with nothing of the account.

/// lrclib's answer for one song.
const GET: &str = "https://lrclib.net/api/get";
/// The longest a status may be (Discord's).
pub const LONGEST: usize = 128;

/// A line of a song: when it's sung, in milliseconds from the start, and
/// its words (none in a break).
pub type Line = (u64, String);

fn encoded(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    encoded
}

/// Where lrclib is asked for a song: its title, its first artist and its
/// length in seconds.
pub fn address(title: &str, artists: &str, seconds: u64) -> String {
    let artist = artists.split(';').next().unwrap_or_default().trim();
    format!(
        "{GET}?track_name={}&artist_name={}&duration={seconds}",
        encoded(title.trim()),
        encoded(artist),
    )
}

/// A time as LRC writes it, mm:ss.xx, in milliseconds.
fn stamp(written: &str) -> Option<u64> {
    let (minutes, seconds) = written.split_once(':')?;
    let minutes: u64 = minutes.trim().parse().ok()?;
    let seconds: f64 = seconds.trim().parse().ok()?;
    (seconds.is_finite() && (0.0..60.0).contains(&seconds)).then(|| {
        minutes
            .saturating_mul(60_000)
            .saturating_add((seconds * 1000.0).round() as u64)
    })
}

/// LRC's lines in order of time. A line with several times is sung at
/// each; lines without a time (the title, the author) are left out.
pub fn parse(lrc: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for line in lrc.lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        while let Some(inner) = rest.strip_prefix('[')
            && let Some((written, after)) = inner.split_once(']')
            && let Some(time) = stamp(written)
        {
            times.push(time);
            rest = after.trim_start();
        }
        for time in times {
            lines.push((time, rest.trim().to_owned()));
        }
    }
    lines.sort_by_key(|(time, _)| *time);
    lines
}

/// The timed words in lrclib's answer; none when it has only plain words
/// or the song is instrumental.
pub fn synced(body: &[u8]) -> Result<Vec<Line>, String> {
    let answer: serde_json::Value = serde_json::from_slice(body)
        .map_err(|_| "lrclib.net's answer couldn't be read.".to_owned())?;
    let lines = answer["syncedLyrics"]
        .as_str()
        .map(parse)
        .unwrap_or_default();
    if lines.is_empty() {
        return Err("This song has no timed lyrics on lrclib.net.".into());
    }
    Ok(lines)
}

/// The line sung at a point of the song: the last one begun.
pub fn line_at(lines: &[Line], position_ms: u64) -> Option<&str> {
    let after = lines.partition_point(|(time, _)| *time <= position_ms);
    after
        .checked_sub(1)
        .and_then(|at| lines.get(at))
        .map(|(_, words)| words.as_str())
}

/// When the line after the one sung at a point of the song begins, if one
/// does.
pub fn next_begins(lines: &[Line], position_ms: u64) -> Option<u64> {
    let after = lines.partition_point(|(time, _)| *time <= position_ms);
    lines.get(after).map(|(time, _)| *time)
}

/// A line as the status shows it: after the mark, cut to what a status
/// holds; a break shows the mark alone.
pub fn status(mark: &str, words: &str) -> String {
    let mark = mark.trim();
    let whole = if words.is_empty() {
        mark.to_owned()
    } else if mark.is_empty() {
        words.to_owned()
    } else {
        format!("{mark} {words}")
    };
    if whole.chars().count() <= LONGEST {
        return whole;
    }
    let mut cut: String = whole.chars().take(LONGEST - 1).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_is_read_in_order_of_time() {
        let lines = parse(
            "[ti:Song]\n[00:12.50] First\n[01:02.03][00:05.00]Twice\n[00:20.00]\nno time\n[99:99.99] bad",
        );
        assert_eq!(
            lines,
            [
                (5000, "Twice".to_owned()),
                (12_500, "First".to_owned()),
                (20_000, String::new()),
                (62_030, "Twice".to_owned()),
            ]
        );
        assert_eq!(line_at(&lines, 0), None);
        assert_eq!(line_at(&lines, 5000), Some("Twice"));
        assert_eq!(line_at(&lines, 19_999), Some("First"));
        assert_eq!(line_at(&lines, 25_000), Some(""));
        assert_eq!(line_at(&lines, 900_000), Some("Twice"));
        assert_eq!(parse("[18446744073709551615:01.00] far")[0].0, u64::MAX);
    }

    #[test]
    fn lrclib_is_asked_by_title_artist_and_length() {
        assert_eq!(
            address(" Città vuota ", "Mina; Someone", 163),
            "https://lrclib.net/api/get?track_name=Citt%C3%A0%20vuota&artist_name=Mina&duration=163"
        );
        let body = br#"{"id":1,"plainLyrics":"a","syncedLyrics":"[00:01.00] a\n[00:02.00] b"}"#;
        assert_eq!(synced(body).map(|lines| lines.len()), Ok(2));
        assert!(synced(br#"{"plainLyrics":"a","syncedLyrics":null}"#).is_err());
        assert!(synced(b"<html>").is_err());
    }

    #[test]
    fn a_line_fits_a_status() {
        assert_eq!(status("♪", "la la"), "♪ la la");
        assert_eq!(status("♪", ""), "♪");
        assert_eq!(status(" ", "la"), "la");
        let long = status("♪", &"è".repeat(300));
        assert_eq!(long.chars().count(), LONGEST);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn an_artists_comma_is_part_of_the_name() {
        let asked = address("See You Again", "Tyler, The Creator; Kali Uchis", 180);
        assert!(
            asked.contains("artist_name=Tyler%2C%20The%20Creator&"),
            "{asked}"
        );
    }
}
