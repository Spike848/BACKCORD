//! Metadata Scanner, in Plugins: what a received picture says of itself
//! beside its pixels. A JPEG's EXIF and XMP, a PNG's text chunks and its
//! eXIf, a WebP's EXIF and XMP: the camera, the program, the dates, the
//! owner and, above all, where it was taken (GPS). Nothing is changed or
//! sent anywhere: the window downloads the attachment as it would show
//! it (`crate::look_tools::fetch`) and reads it here.

/// What a file says of itself: its kind, each thing found as its label (in
/// English, for the window to translate) and value, where it was taken,
/// and the blocks it's made of that hold more than the picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub kind: &'static str,
    pub found: Vec<(&'static str, String)>,
    /// Latitude and longitude, in degrees, south and west below 0.
    pub gps: Option<(f64, f64)>,
    pub blocks: Vec<String>,
}

impl Report {
    /// Whether it says nothing beyond the picture.
    pub fn clean(&self) -> bool {
        self.found.is_empty() && self.gps.is_none() && self.blocks.is_empty()
    }

    /// The place on a map, as a link anyone can open.
    pub fn map_link(&self) -> Option<String> {
        self.gps
            .map(|(lat, lon)| format!("https://www.openstreetmap.org/?mlat={lat:.6}&mlon={lon:.6}#map=16/{lat:.6}/{lon:.6}"))
    }
}

/// The longest a value shows, in characters.
const LONGEST: usize = 200;

/// Reads `bytes`, a picture of any kind; one BACKCORD doesn't know
/// says only that.
pub fn scan(bytes: &[u8]) -> Report {
    let mut report = Report::default();
    if bytes.starts_with(&[0xff, 0xd8]) {
        report.kind = "JPEG";
        jpeg(bytes, &mut report);
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        report.kind = "PNG";
        png(bytes, &mut report);
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        report.kind = "WebP";
        webp(bytes, &mut report);
    } else if bytes.starts_with(b"GIF8") {
        report.kind = "GIF";
        gif(bytes, &mut report);
    } else {
        report.kind = "other";
    }
    report
}

/// Text as it may be shown: printable, trimmed, at most [`LONGEST`].
fn shown(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(LONGEST)
        .collect();
    text.trim().to_owned()
}

fn push(report: &mut Report, label: &'static str, value: String) {
    if !value.is_empty()
        && !report
            .found
            .iter()
            .any(|(had, was)| *had == label && *was == value)
    {
        report.found.push((label, value));
    }
}

fn jpeg(bytes: &[u8], report: &mut Report) {
    let mut at = 2;
    while at + 4 <= bytes.len() {
        if bytes[at] != 0xff {
            break;
        }
        let marker = bytes[at + 1];
        // Fill bytes, and markers with no length.
        if marker == 0xff {
            at += 1;
            continue;
        }
        if matches!(marker, 0xd0..=0xd9 | 0x01) {
            at += 2;
            continue;
        }
        let length = usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
        let Some(data) = bytes.get(at + 4..at + 2 + length) else {
            break;
        };
        match marker {
            0xe1 if data.starts_with(b"Exif\0\0") => tiff(&data[6..], report),
            0xe1 if data.starts_with(b"http://ns.adobe.com/xap/1.0/") => {
                block(report, "XMP");
                xmp(data, report);
            }
            0xed => block(report, "Photoshop (IPTC)"),
            0xe2 if data.starts_with(b"ICC_PROFILE") => {}
            0xfe => push(report, "Comment", shown(data)),
            // The picture itself starts: no more metadata.
            0xda => break,
            _ => {}
        }
        at += 2 + length;
    }
}

fn png(bytes: &[u8], report: &mut Report) {
    let mut at = 8;
    while at + 12 <= bytes.len() {
        let length =
            u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
        let kind = &bytes[at + 4..at + 8];
        let Some(data) = bytes.get(at + 8..(at + 8).saturating_add(length)) else {
            break;
        };
        match kind {
            b"tEXt" => {
                let (key, value) = split_nul(data);
                text_chunk(report, key, value);
            }
            b"iTXt" => {
                let (key, rest) = split_nul(data);
                // Compressed, its language and its translated keyword.
                let compressed = rest.first().copied().unwrap_or(0) == 1;
                let rest = rest.get(2..).unwrap_or_default();
                let (_, rest) = split_nul(rest);
                let (_, value) = split_nul(rest);
                if compressed {
                    block(report, &format!("iTXt: {}", shown(key)));
                } else {
                    text_chunk(report, key, value);
                }
            }
            b"zTXt" => block(report, &format!("zTXt: {}", shown(split_nul(data).0))),
            b"eXIf" => tiff(data, report),
            b"tIME" if data.len() >= 7 => push(
                report,
                "Last changed",
                format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                    u16::from_be_bytes([data[0], data[1]]),
                    data[2],
                    data[3],
                    data[4],
                    data[5],
                    data[6]
                ),
            ),
            b"IEND" => break,
            _ => {}
        }
        at += 12 + length;
    }
}

/// A PNG text chunk: XMP read for what it says, the rest by keyword.
fn text_chunk(report: &mut Report, key: &[u8], value: &[u8]) {
    let key = shown(key);
    if key == "XML:com.adobe.xmp" {
        block(report, "XMP");
        xmp(value, report);
        return;
    }
    let label = match key.to_ascii_lowercase().as_str() {
        "software" => "Software",
        "author" => "Author",
        "copyright" => "Copyright",
        "creation time" => "Taken",
        "comment" | "description" => "Comment",
        "title" => "Title",
        "source" => "Device",
        // Stable Diffusion's and ComfyUI's prompts.
        "parameters" | "prompt" | "workflow" => "AI prompt",
        _ => {
            block(report, &format!("tEXt: {key}"));
            return;
        }
    };
    push(report, label, shown(value));
}

fn webp(bytes: &[u8], report: &mut Report) {
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let kind = &bytes[at..at + 4];
        let length =
            u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]])
                as usize;
        let Some(data) = bytes.get(at + 8..(at + 8).saturating_add(length)) else {
            break;
        };
        match kind {
            b"EXIF" => tiff(data.strip_prefix(b"Exif\0\0").unwrap_or(data), report),
            b"XMP " => {
                block(report, "XMP");
                xmp(data, report);
            }
            _ => {}
        }
        // Chunks are padded to an even length.
        at += 8 + length + (length & 1);
    }
}

fn gif(bytes: &[u8], report: &mut Report) {
    /// How many bytes the colours that follow take, as these flags say.
    fn colours(flags: u8) -> usize {
        if flags & 0x80 == 0 {
            0
        } else {
            3 << ((flags & 7) + 1)
        }
    }
    let Some(&flags) = bytes.get(10) else {
        return;
    };
    let mut at = 13 + colours(flags);
    // Block by block: a comment's first bytes may be anywhere in a picture's.
    while let Some(&kind) = bytes.get(at) {
        let comment = match kind {
            0x21 => bytes.get(at + 1) == Some(&0xfe),
            0x2c => false,
            _ => return,
        };
        at += match kind {
            0x21 => 2,
            _ => 11 + colours(bytes.get(at + 9).copied().unwrap_or_default()),
        };
        let mut said = Vec::new();
        while let Some(&size) = bytes.get(at) {
            at += 1;
            if size == 0 {
                break;
            }
            let Some(part) = bytes.get(at..at + usize::from(size)) else {
                break;
            };
            if comment {
                said.extend_from_slice(part);
            }
            at += usize::from(size);
        }
        if comment {
            push(report, "Comment", shown(&said));
        }
    }
}

fn block(report: &mut Report, name: &str) {
    if !report.blocks.iter().any(|had| had == name) {
        report.blocks.push(name.to_owned());
    }
}

fn split_nul(data: &[u8]) -> (&[u8], &[u8]) {
    match data.iter().position(|&byte| byte == 0) {
        Some(at) => (&data[..at], &data[at + 1..]),
        None => (data, &[]),
    }
}

/// What XMP says that matters: its tool, its dates and its GPS, read as
/// text without an XML parser, as attributes or as elements.
fn xmp(data: &[u8], report: &mut Report) {
    let text = String::from_utf8_lossy(data);
    let get = |name: &str| -> Option<String> {
        let attribute = format!("{name}=\"");
        if let Some(start) = text.find(&attribute) {
            let rest = &text[start + attribute.len()..];
            return rest.split('"').next().map(|value| shown(value.as_bytes()));
        }
        let open = format!("<{name}>");
        let start = text.find(&open)? + open.len();
        let rest = &text[start..];
        rest.split('<').next().map(|value| shown(value.as_bytes()))
    };
    if let Some(tool) = get("xmp:CreatorTool") {
        push(report, "Software", tool);
    }
    if let Some(date) = get("xmp:CreateDate").or_else(|| get("photoshop:DateCreated")) {
        push(report, "Taken", date);
    }
    if let Some(make) = get("tiff:Make") {
        push(report, "Camera maker", make);
    }
    if let Some(model) = get("tiff:Model") {
        push(report, "Camera model", model);
    }
    if report.gps.is_none()
        && let (Some(lat), Some(lon)) = (get("exif:GPSLatitude"), get("exif:GPSLongitude"))
        && let (Some(lat), Some(lon)) = (xmp_degrees(&lat), xmp_degrees(&lon))
    {
        report.gps = Some((lat, lon));
    }
}

/// XMP's GPS form: "45,30.5N" or "45,30,15N", or plain degrees.
fn xmp_degrees(value: &str) -> Option<f64> {
    let value = value.trim();
    let (number, sign) = match value.chars().last()? {
        'N' | 'E' => (&value[..value.len() - 1], 1.0),
        'S' | 'W' => (&value[..value.len() - 1], -1.0),
        _ => (value, 1.0),
    };
    let parts: Vec<f64> = number
        .split(',')
        .map(|part| part.trim().parse().ok())
        .collect::<Option<_>>()?;
    let degrees = match parts.as_slice() {
        [d] => *d,
        [d, m] => d + m / 60.0,
        [d, m, s] => d + m / 60.0 + s / 3600.0,
        _ => return None,
    };
    Some(degrees * sign)
}

/// A TIFF structure, as EXIF is: its first directory, then the EXIF and
/// GPS ones it points to.
fn tiff(data: &[u8], report: &mut Report) {
    let little = match data.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => return,
    };
    let tiff = Tiff { data, little };
    block(report, "EXIF");
    let Some(first) = tiff.u32(4) else {
        return;
    };
    let mut exif = None;
    let mut gps = None;
    for entry in tiff.entries(first as usize) {
        match entry.tag {
            0x010f => push(report, "Camera maker", tiff.ascii(&entry)),
            0x0110 => push(report, "Camera model", tiff.ascii(&entry)),
            0x0131 => push(report, "Software", tiff.ascii(&entry)),
            0x0132 => push(report, "Last changed", tiff.ascii(&entry)),
            0x013b => push(report, "Author", tiff.ascii(&entry)),
            0x8298 => push(report, "Copyright", tiff.ascii(&entry)),
            0x010e => push(report, "Comment", tiff.ascii(&entry)),
            0x8769 => exif = tiff.long(&entry),
            0x8825 => gps = tiff.long(&entry),
            _ => {}
        }
    }
    if let Some(exif) = exif {
        for entry in tiff.entries(exif as usize) {
            match entry.tag {
                0x9003 => push(report, "Taken", tiff.ascii(&entry)),
                0xa430 => push(report, "Camera owner", tiff.ascii(&entry)),
                0xa431 => push(report, "Camera serial number", tiff.ascii(&entry)),
                0xa434 => push(report, "Lens", tiff.ascii(&entry)),
                0x9286 => push(report, "Comment", tiff.comment(&entry)),
                _ => {}
            }
        }
    }
    if let Some(gps) = gps {
        let (mut lat, mut lon, mut lat_ref, mut lon_ref) = (None, None, b'N', b'E');
        for entry in tiff.entries(gps as usize) {
            match entry.tag {
                1 => {
                    lat_ref = tiff
                        .bytes(&entry)
                        .and_then(|b| b.first().copied())
                        .unwrap_or(b'N');
                }
                2 => lat = tiff.degrees(&entry),
                3 => {
                    lon_ref = tiff
                        .bytes(&entry)
                        .and_then(|b| b.first().copied())
                        .unwrap_or(b'E');
                }
                4 => lon = tiff.degrees(&entry),
                6 => {
                    if let Some(height) = tiff.rational(&entry, 0) {
                        push(report, "Altitude", format!("{height:.0} m"));
                    }
                }
                _ => {}
            }
        }
        if let (Some(lat), Some(lon)) = (lat, lon)
            && (lat != 0.0 || lon != 0.0)
        {
            let lat = if lat_ref == b'S' { -lat } else { lat };
            let lon = if lon_ref == b'W' { -lon } else { lon };
            report.gps = Some((lat, lon));
        }
    }
}

struct Tiff<'a> {
    data: &'a [u8],
    little: bool,
}

/// A directory's entry: its tag, type, count and the four bytes that hold
/// its value or where it is.
struct Entry {
    tag: u16,
    kind: u16,
    count: u32,
    at: usize,
}

impl Tiff<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let bytes: [u8; 2] = self.data.get(at..at + 2)?.try_into().ok()?;
        Some(if self.little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let bytes: [u8; 4] = self.data.get(at..at + 4)?.try_into().ok()?;
        Some(if self.little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    }

    /// A directory's entries, at most 500 of them.
    fn entries(&self, at: usize) -> Vec<Entry> {
        let Some(count) = self.u16(at) else {
            return Vec::new();
        };
        (0..usize::from(count).min(500))
            .filter_map(|index| {
                let base = at + 2 + index * 12;
                Some(Entry {
                    tag: self.u16(base)?,
                    kind: self.u16(base + 2)?,
                    count: self.u32(base + 4)?,
                    at: base + 8,
                })
            })
            .collect()
    }

    /// An entry's value's bytes, wherever they are.
    /// A comment after the eight bytes that say how it's written.
    fn comment(&self, entry: &Entry) -> String {
        let bytes = self.bytes(entry).unwrap_or_default();
        let Some((written, text)) = bytes.split_at_checked(8) else {
            return String::new();
        };
        if written != b"UNICODE\0" {
            return shown(text);
        }
        let units = text.as_chunks::<2>().0.iter().map(|unit| {
            if self.little {
                u16::from_le_bytes(*unit)
            } else {
                u16::from_be_bytes(*unit)
            }
        });
        let text: String = char::decode_utf16(units)
            .map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        shown(text.as_bytes())
    }

    fn bytes(&self, entry: &Entry) -> Option<&[u8]> {
        let size = match entry.kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => return None,
        };
        let length = (entry.count as usize).checked_mul(size)?;
        let start = if length <= 4 {
            entry.at
        } else {
            self.u32(entry.at)? as usize
        };
        self.data.get(start..start.checked_add(length)?)
    }

    fn ascii(&self, entry: &Entry) -> String {
        let bytes = self.bytes(entry).unwrap_or_default();
        shown(split_nul(bytes).0)
    }

    fn long(&self, entry: &Entry) -> Option<u32> {
        match entry.kind {
            4 => self.u32(entry.at),
            3 => self.u16(entry.at).map(u32::from),
            _ => None,
        }
    }

    /// The `index`th of an entry's unsigned fractions.
    fn rational(&self, entry: &Entry, index: usize) -> Option<f64> {
        if entry.kind != 5 || index >= entry.count as usize {
            return None;
        }
        let start = self.u32(entry.at)? as usize + index * 8;
        let (top, bottom) = (self.u32(start)?, self.u32(start + 4)?);
        (bottom != 0).then(|| f64::from(top) / f64::from(bottom))
    }

    /// Degrees, minutes and seconds, as GPS keeps them, in degrees.
    fn degrees(&self, entry: &Entry) -> Option<f64> {
        let degrees = self.rational(entry, 0)?;
        let minutes = self.rational(entry, 1).unwrap_or(0.0);
        let seconds = self.rational(entry, 2).unwrap_or(0.0);
        Some(degrees + minutes / 60.0 + seconds / 3600.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A little-endian TIFF with a Make, a Software, and GPS 45°30'0" N,
    /// 9°15'0" W.
    fn exif() -> Vec<u8> {
        let mut t: Vec<u8> = b"II*\0".to_vec();
        t.extend(8u32.to_le_bytes());
        // IFD0 at 8: 3 entries.
        let ifd0 = 8;
        let ifd0_size = 2 + 3 * 12 + 4;
        let make_at = ifd0 + ifd0_size;
        let make = b"Canon\0";
        let soft_at = make_at + make.len();
        let soft = b"GIMP 2.10\0";
        let gps_at = soft_at + soft.len();
        let gps_size = 2 + 4 * 12 + 4;
        let lat_at = gps_at + gps_size;
        let lon_at = lat_at + 24;
        let entry = |t: &mut Vec<u8>, tag: u16, kind: u16, count: u32, value: u32| {
            t.extend(tag.to_le_bytes());
            t.extend(kind.to_le_bytes());
            t.extend(count.to_le_bytes());
            t.extend(value.to_le_bytes());
        };
        t.extend(3u16.to_le_bytes());
        entry(&mut t, 0x010f, 2, make.len() as u32, make_at as u32);
        entry(&mut t, 0x0131, 2, soft.len() as u32, soft_at as u32);
        entry(&mut t, 0x8825, 4, 1, gps_at as u32);
        t.extend(0u32.to_le_bytes());
        t.extend(make);
        t.extend(soft);
        t.extend(4u16.to_le_bytes());
        entry(&mut t, 1, 2, 2, u32::from_le_bytes([b'N', 0, 0, 0]));
        entry(&mut t, 2, 5, 3, lat_at as u32);
        entry(&mut t, 3, 2, 2, u32::from_le_bytes([b'W', 0, 0, 0]));
        entry(&mut t, 4, 5, 3, lon_at as u32);
        t.extend(0u32.to_le_bytes());
        for (top, bottom) in [(45, 1), (30, 1), (0, 1), (9, 1), (15, 1), (0, 1)] {
            t.extend((top as u32).to_le_bytes());
            t.extend((bottom as u32).to_le_bytes());
        }
        t
    }

    #[test]
    fn a_jpegs_exif_gives_its_camera_program_and_place() {
        let tiff = exif();
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe1];
        jpeg.extend(((tiff.len() + 8) as u16).to_be_bytes());
        jpeg.extend(b"Exif\0\0");
        jpeg.extend(&tiff);
        jpeg.extend([0xff, 0xfe, 0, 7]);
        jpeg.extend(b"hello");
        jpeg.extend([0xff, 0xda, 0, 2, 0xff, 0xd9]);
        let report = scan(&jpeg);
        assert_eq!(report.kind, "JPEG");
        assert!(report.found.contains(&("Camera maker", "Canon".to_owned())));
        assert!(report.found.contains(&("Software", "GIMP 2.10".to_owned())));
        assert!(report.found.contains(&("Comment", "hello".to_owned())));
        let (lat, lon) = report.gps.expect("a place");
        assert!((lat - 45.5).abs() < 1e-9);
        assert!((lon + 9.25).abs() < 1e-9);
        assert!(report.map_link().unwrap().contains("mlat=45.500000"));
        assert!(!report.clean());
    }

    #[test]
    fn a_pngs_text_chunks_and_exif_are_read() {
        let chunk = |kind: &[u8], data: &[u8]| {
            let mut out = (data.len() as u32).to_be_bytes().to_vec();
            out.extend(kind);
            out.extend(data);
            out.extend([0; 4]);
            out
        };
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend(chunk(b"IHDR", &[0; 13]));
        png.extend(chunk(b"tEXt", b"Software\0Photoshop"));
        png.extend(chunk(b"tEXt", b"parameters\0a cat, 4k"));
        png.extend(chunk(b"tEXt", b"Weird\0x"));
        png.extend(chunk(b"eXIf", &exif()));
        png.extend(chunk(b"IEND", &[]));
        let report = scan(&png);
        assert_eq!(report.kind, "PNG");
        assert!(report.found.contains(&("Software", "Photoshop".to_owned())));
        assert!(
            report
                .found
                .contains(&("AI prompt", "a cat, 4k".to_owned()))
        );
        assert!(report.blocks.contains(&"tEXt: Weird".to_owned()));
        assert!(report.gps.is_some());
    }

    #[test]
    fn a_bare_picture_is_clean_and_junk_does_no_harm() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend([0, 0, 0, 0]);
        png.extend(b"IEND");
        png.extend([0; 4]);
        assert!(scan(&png).clean());
        assert_eq!(scan(b"hello").kind, "other");
        // Truncated and lying lengths stop the reading, not the program.
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe1, 0xff, 0xff];
        jpeg.extend(b"Exif\0\0II*\0");
        assert!(scan(&jpeg).clean());
        let mut tiff = b"II*\0".to_vec();
        tiff.extend(8u32.to_le_bytes());
        tiff.extend(400u16.to_le_bytes());
        let mut report = Report::default();
        super::tiff(&tiff, &mut report);
        assert!(report.gps.is_none());
    }

    #[test]
    fn xmp_says_its_tool_and_place() {
        let mut report = Report::default();
        xmp(
            br#"<x:xmpmeta xmp:CreatorTool="Lightroom" exif:GPSLatitude="45,30.0N" exif:GPSLongitude="9,15.0W"/>"#,
            &mut report,
        );
        assert_eq!(report.found, vec![("Software", "Lightroom".to_owned())]);
        let (lat, lon) = report.gps.unwrap();
        assert!((lat - 45.5).abs() < 1e-9 && (lon + 9.25).abs() < 1e-9);
    }

    #[test]
    fn a_gifs_pictures_hold_no_comments() {
        let mut gif = b"GIF89a".to_vec();
        gif.extend([1, 0, 1, 0, 0x80, 0, 0]);
        // Its colours, which may be any bytes.
        gif.extend([0x21, 0xfe, 3, b'x', b'y', b'z']);
        gif.extend([0x21, 0xf9, 4, 0, 0, 0, 0, 0]);
        gif.extend([0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2]);
        gif.extend([6, 0x21, 0xfe, 3, b'a', b'b', b'c', 0]);
        let mut clean = gif.clone();
        clean.push(0x3b);
        assert!(scan(&clean).clean());
        gif.extend([0x21, 0xfe, 5]);
        gif.extend(b"hello");
        gif.extend([0, 0x3b]);
        assert_eq!(scan(&gif).found, vec![("Comment", "hello".to_owned())]);
    }

    #[test]
    fn an_exif_comment_in_utf_16_reads_as_written() {
        for little in [true, false] {
            let two = |value: u16| {
                if little {
                    value.to_le_bytes()
                } else {
                    value.to_be_bytes()
                }
            };
            let four = |value: u32| {
                if little {
                    value.to_le_bytes()
                } else {
                    value.to_be_bytes()
                }
            };
            let mut comment = b"UNICODE\0".to_vec();
            comment.extend("a cat".encode_utf16().flat_map(two));
            let mut t = if little {
                b"II".to_vec()
            } else {
                b"MM".to_vec()
            };
            t.extend(two(42));
            t.extend(four(8));
            for (tag, kind, count, value) in
                [(0x8769, 4, 1, 26), (0x9286, 7, comment.len() as u32, 44)]
            {
                t.extend(two(1));
                t.extend(two(tag));
                t.extend(two(kind));
                t.extend(four(count));
                t.extend(four(value));
                t.extend(four(0));
            }
            t.extend(&comment);
            let mut report = Report::default();
            super::tiff(&t, &mut report);
            assert_eq!(report.found, vec![("Comment", "a cat".to_owned())]);
        }
    }
}
