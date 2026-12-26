//! Broken data for this crate's readers: settings backups, pictures chosen
//! as icons, GIFs to be cut and other services' answers. `layout.json`'s
//! test is beside its reader. See backcord-discord's broken.rs, which makes
//! the data.

use std::sync::Arc;

use serde_json::json;

use crate::broken::{MIB, throw, throw_json};

fn gif() -> Vec<u8> {
    include_bytes!("../../../testing/fixtures/gifs/hello.gif").to_vec()
}

#[test]
fn broken_data_backups_are_refused_or_asked_about() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut backup = crate::settings::backup::export(folder.path()).expect("a backup");
    backup["settings"] = json!({
        "theme": "sakura", "zoom": 1.25, "compact": true, "picker_width": 500.0,
        "first_version": "1.0.0", "show_reactions": false, "keybinds": {"mute": "Ctrl+M"},
    });
    let text = serde_json::to_vec(&backup).expect("json");
    let elsewhere = tempfile::tempdir().expect("a folder");
    throw_json("backup values", vec![backup], 64 * MIB, move |value| {
        let bytes = serde_json::to_vec(value).expect("json");
        let _ = crate::settings::backup::read(folder.path(), &bytes);
    });
    throw("backup files", vec![text], 64 * MIB, move |data| {
        let _ = crate::settings::backup::read(elsewhere.path(), data);
    });
}

#[test]
fn broken_data_icons_and_gifs_are_read_or_refused() {
    let mut still = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(30, 20, image::Rgba([1, 2, 3, 200]))
        .write_to(&mut still, image::ImageFormat::Png)
        .expect("it encodes");
    let samples = vec![
        still.into_inner(),
        gif(),
        include_bytes!("../../../testing/fixtures/gifs/wave.webp").to_vec(),
    ];
    // A frame may take what a picture of one's own may, and be made anew
    // for the next.
    let most = 3 * backcord_core::decode_limits::OWN_BYTES as usize;
    throw("icons", samples, most, |data| {
        let _ = crate::icon_skins::read(data);
    });
    throw("gifs to cut", vec![gif()], most, |data| {
        let _ = crate::reply_extras::read_gif(Arc::from(data));
        let _ = crate::reply_extras::read_frame(data, 1);
    });
}

#[test]
fn broken_data_services_answers_are_read_or_refused() {
    let samples = vec![
        json!({"data": [{"id": "1", "type": "anime", "mal_id": 5, "url": "https://example.com/a",
            "title": "T", "score": 8.1, "episodes": 12,
            "attributes": {"canonicalTitle": "T", "slug": "t", "averageRating": "80", "synopsis": "é💥",
                "posterImage": {"small": "https://example.com/a.png"}},
            "images": {"jpg": {"image_url": "https://example.com/a.png"}}}]}),
        json!({"data": [{"preview": "https://example.com/a.mp3"}],
            "results": [{"previewUrl": "https://example.com/a.m4a"}], "preview": "https://example.com/a"}),
    ];
    throw_json("services' answers", samples, 8 * MIB, |value| {
        let body = value.to_string();
        let body = body.as_bytes();
        let _ = crate::outside_services::kitsu_found(body);
        let _ = crate::outside_services::jikan_found(body);
        let _ = crate::music_previews::deezer_preview(body);
        let _ = crate::music_previews::apple_preview(body);
    });
    let page = br#"<html><head><meta property="og:title" content="Song &amp; &#x1F4A5; more">
        <title>Song - Artist | TIDAL</title></head><script>{"audioPreview":{"url":"https://p.scdn.co/mp3-preview/ab"}}</script>"#;
    throw("music pages", vec![page.to_vec()], 8 * MIB, |data| {
        let _ = crate::music_previews::spotify_preview(data);
        let _ = crate::music_previews::tidal_words(data);
    });
}
