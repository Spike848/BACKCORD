//! Downloads and pictures for the window's look plug-ins: Metadata
//! Scanner's attachments, Living Accent's Spotify cover and Font Loader's
//! Google Fonts. Plain GETs to the address given, with no account's token
//! or cookie: Discord's attachments, Spotify's covers and Google's fonts
//! are public. They go through Security's proxy and encrypted DNS, over
//! HTTPS alone and only to the internet (`backcord_discord::safe_fetch`).

/// The most a download may be: an attachment up to Nitro's size is cut
/// there, which metadata at the start of a file survives.
pub const MOST: usize = 32 * 1024 * 1024;

/// The bytes at `url`, at most `limit`, or why not. Only https.
pub async fn fetch(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err("This isn't a web address.".to_owned());
    }
    let mut answer = backcord_discord::safe_fetch::ask(url)
        .await
        .map_err(|_| "It couldn't be downloaded.".to_owned())?;
    if !answer.status().is_success() {
        return Err(format!(
            "It couldn't be downloaded ({}).",
            answer.status().as_u16()
        ));
    }
    let mut bytes = Vec::new();
    while let Some(part) = answer
        .chunk()
        .await
        .map_err(|_| "It couldn't be downloaded.".to_owned())?
    {
        let room = limit.saturating_sub(bytes.len());
        bytes.extend_from_slice(&part[..part.len().min(room)]);
        if bytes.len() >= limit {
            break;
        }
    }
    Ok(bytes)
}

/// Living Accent: the colour a cover gives the window's accent, as
/// 0xRRGGBB: the one that stands out most in it, lit as neon so buttons in
/// it read on a dark or light ground. None for a picture that isn't one.
pub fn picture_accent(bytes: &[u8]) -> Option<u32> {
    let picture = image::load_from_memory(bytes)
        .ok()?
        .thumbnail(64, 64)
        .into_rgba8();
    let colour =
        crate::dominant_colour::dominant(picture.as_raw(), crate::dominant_colour::Order::Rgba)?;
    Some(crate::dominant_colour::neon(colour))
}

/// Living Accent's cover at `url`, as [`picture_accent`] makes it.
pub async fn cover_accent(url: String) -> Option<u32> {
    let bytes = fetch(&url, 4 * 1024 * 1024).await.ok()?;
    tokio::task::spawn_blocking(move || picture_accent(&bytes))
        .await
        .ok()
        .flatten()
}

/// Metadata Scanner: the attachment at `url` downloaded and read.
pub async fn scan_url(url: String) -> Result<crate::metadata_scan::Report, String> {
    let bytes = fetch(&url, MOST).await?;
    tokio::task::spawn_blocking(move || crate::metadata_scan::scan(&bytes))
        .await
        .map_err(|error| error.to_string())
}

/// Font Loader: the faces of Google Fonts' `family` (regular, medium,
/// semibold and bold, those it has), from `folder` once they were downloaded
/// there, else from Google and kept there. Only the family's name goes to
/// Google.
pub async fn google_font(
    family: String,
    folder: std::path::PathBuf,
) -> Result<Vec<Vec<u8>>, String> {
    let family = family.trim().to_owned();
    if family.is_empty()
        || family.len() > 60
        || !family
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == ' ')
    {
        return Err("A font's name has only letters, digits and spaces.".to_owned());
    }
    let folder = folder.join(family.replace(' ', "_"));
    let kept = read_faces(&folder);
    if !kept.is_empty() {
        return Ok(kept);
    }
    let name = family.replace(' ', "+");
    let mut css = fetch(
        &format!("https://fonts.googleapis.com/css2?family={name}:wght@400;500;600;700"),
        256 * 1024,
    )
    .await;
    // A family without all four weights is refused whole: its regular alone.
    if css.is_err() {
        css = fetch(
            &format!("https://fonts.googleapis.com/css2?family={name}"),
            256 * 1024,
        )
        .await;
    }
    let css = css.map_err(|_| format!("Google Fonts has no font named {family}."))?;
    let faces = font_faces(&String::from_utf8_lossy(&css));
    if faces.is_empty() {
        return Err(format!("Google Fonts has no font named {family}."));
    }
    let mut fonts = Vec::new();
    for (weight, url) in faces {
        fonts.push((weight, fetch(&url, 16 * 1024 * 1024).await?));
    }
    // Kept once all came: some alone would be taken for the whole family
    // from then on.
    let _ = std::fs::create_dir_all(&folder);
    let file = |weight: &u16| folder.join(format!("{weight}.ttf"));
    let kept = fonts
        .iter()
        .try_for_each(|(weight, bytes)| backcord_discord::kept_file::replace(&file(weight), bytes));
    if let Err(error) = kept {
        tracing::warn!(%error, "could not keep a font; it's downloaded again next time");
        for (weight, _) in &fonts {
            let _ = std::fs::remove_file(file(weight));
        }
    }
    Ok(fonts.into_iter().map(|(_, bytes)| bytes).collect())
}

/// The faces kept in `folder`, by weight.
fn read_faces(folder: &std::path::Path) -> Vec<Vec<u8>> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "ttf"))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| std::fs::read(path).ok())
        .filter(|bytes| bytes.len() > 4)
        .collect()
}

/// The upright faces a Google Fonts stylesheet offers: each weight once,
/// with its file's address.
pub fn font_faces(css: &str) -> Vec<(u16, String)> {
    let mut faces: Vec<(u16, String)> = Vec::new();
    for block in css.split("@font-face").skip(1) {
        let block = block.split('}').next().unwrap_or_default();
        if block.contains("font-style: italic") {
            continue;
        }
        let weight = block
            .split("font-weight:")
            .nth(1)
            .and_then(|rest| rest.trim().split(';').next())
            .and_then(|weight| weight.trim().parse().ok())
            .unwrap_or(400);
        let Some(url) = block
            .split("url(")
            .nth(1)
            .and_then(|rest| rest.split(')').next())
            .map(|url| url.trim_matches(['"', '\'']).to_owned())
            .filter(|url| url.starts_with("https://fonts.gstatic.com/"))
        else {
            continue;
        };
        if !faces.iter().any(|(had, _)| *had == weight) {
            faces.push((weight, url));
        }
    }
    faces
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_red_cover_gives_a_red_accent() {
        let mut png = Vec::new();
        let picture = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 20, 30, 255]));
        picture
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let accent = super::picture_accent(&png).expect("a colour");
        let (red, green, blue) = (accent >> 16, (accent >> 8) & 0xff, accent & 0xff);
        assert!(red > green && red > blue, "{accent:06x}");
        assert_eq!(super::picture_accent(b"not a picture"), None);
    }

    #[test]
    fn a_stylesheets_upright_faces_are_found_once_each() {
        let css = "/* latin */
@font-face {
  font-family: 'Inter';
  font-style: normal;
  font-weight: 400;
  src: url(https://fonts.gstatic.com/s/inter/a.ttf) format('truetype');
}
@font-face {
  font-family: 'Inter';
  font-style: italic;
  font-weight: 400;
  src: url(https://fonts.gstatic.com/s/inter/i.ttf) format('truetype');
}
@font-face {
  font-style: normal;
  font-weight: 700;
  src: url(https://fonts.gstatic.com/s/inter/b.ttf) format('truetype');
}
@font-face {
  font-weight: 700;
  src: url(https://fonts.gstatic.com/s/inter/b2.ttf);
}
@font-face {
  font-weight: 500;
  src: url(https://evil.example/x.ttf);
}";
        assert_eq!(
            super::font_faces(css),
            vec![
                (400, "https://fonts.gstatic.com/s/inter/a.ttf".to_owned()),
                (700, "https://fonts.gstatic.com/s/inter/b.ttf".to_owned()),
            ]
        );
    }

    #[tokio::test]
    async fn odd_names_and_addresses_are_refused() {
        let folder = std::env::temp_dir();
        assert!(
            super::google_font("../../etc".into(), folder.clone())
                .await
                .is_err()
        );
        assert!(super::google_font(String::new(), folder).await.is_err());
    }

    #[tokio::test]
    async fn only_web_addresses_are_fetched() {
        assert!(super::fetch("file:///etc/passwd", 10).await.is_err());
    }
}
