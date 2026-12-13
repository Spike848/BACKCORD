//! External Upload: a file goes to Catbox (kept) or Litterbox (gone after
//! the time chosen), and its link goes in the message, for files larger
//! than Discord takes. Neither needs an account. Requests go through
//! Security's proxy and encrypted DNS (`net::configure`); the answer must
//! be a link on the host's own domain.

use std::{path::Path, sync::OnceLock, time::Duration};

use reqwest::Client;

const TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// The hosts, as Settings lists them: name, largest file, and Litterbox's
/// time (none for Catbox, which keeps files).
pub const HOSTS: [(&str, u64, Option<&str>); 5] = [
    ("Catbox", 200 * 1024 * 1024, None),
    ("Litterbox · 1 h", 1024 * 1024 * 1024, Some("1h")),
    ("Litterbox · 12 h", 1024 * 1024 * 1024, Some("12h")),
    ("Litterbox · 24 h", 1024 * 1024 * 1024, Some("24h")),
    ("Litterbox · 72 h", 1024 * 1024 * 1024, Some("72h")),
];

const CATBOX: &str = "https://catbox.moe/user/api.php";
const LITTERBOX: &str = "https://litterbox.catbox.moe/resources/internals/api.php";

fn client() -> Option<&'static Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            crate::net::configure(Client::builder())
                .user_agent("BACKCORD")
                .timeout(TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok()
        })
        .as_ref()
}

/// A multipart form's body with these text fields and the file last, and
/// its content type.
#[cfg(test)]
fn form(boundary: &str, fields: &[(&str, &str)], name: &str, data: &[u8]) -> Vec<u8> {
    form_with(boundary, fields, "fileToUpload", name, data)
}

/// [`form`] with the file under the field `file_field`.
#[cfg(test)]
fn form_with(
    boundary: &str,
    fields: &[(&str, &str)],
    file_field: &str,
    name: &str,
    data: &[u8],
) -> Vec<u8> {
    let mut body = Vec::with_capacity(data.len() + 512);
    form_head(&mut body, boundary, fields, file_field, name);
    body.extend_from_slice(data);
    form_tail(&mut body, boundary);
    body
}

/// [`form_with`] for the file at `path`, of `size` bytes, read straight
/// into the body: a large upload is in memory once, not twice.
async fn form_from(
    boundary: &str,
    fields: &[(&str, &str)],
    file_field: &str,
    path: &Path,
    size: u64,
) -> Result<Vec<u8>, String> {
    use tokio::io::AsyncReadExt as _;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let mut body = Vec::new();
    body.try_reserve_exact(
        usize::try_from(size)
            .unwrap_or(usize::MAX)
            .saturating_add(512),
    )
    .map_err(|_| "BACKCORD couldn't read the file.")?;
    form_head(&mut body, boundary, fields, file_field, &name);
    tokio::fs::File::open(path)
        .await
        .map_err(|_| "BACKCORD couldn't read the file.")?
        .read_to_end(&mut body)
        .await
        .map_err(|_| "BACKCORD couldn't read the file.")?;
    form_tail(&mut body, boundary);
    Ok(body)
}

/// A form's text fields and the file's part up to its bytes.
fn form_head(
    body: &mut Vec<u8>,
    boundary: &str,
    fields: &[(&str, &str)],
    file_field: &str,
    name: &str,
) {
    for (field, value) in fields {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    let name: String = name
        .chars()
        .map(|c| {
            if c == '"' || c == '\\' || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{file_field}\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
}

/// What closes a form after the file's bytes.
fn form_tail(body: &mut Vec<u8>, boundary: &str) {
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
}

/// A form's boundary for a file of `size` bytes, unlikely to be in it.
fn boundary(size: u64) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos())
        .unwrap_or_default();
    format!("----BACKCORDformboundary{nanos:x}{size:x}")
}

/// Whether the host's answer is a link it gave: on its own domain.
fn link_from(answer: &str, litter: bool) -> Option<String> {
    let link = answer.trim();
    let host = if litter {
        "https://litter.catbox.moe/"
    } else {
        "https://files.catbox.moe/"
    };
    (link.starts_with(host) && link.len() > host.len() && !link.contains(char::is_whitespace))
        .then(|| link.to_owned())
}

/// Uploads `path` to the host at `host` of [`HOSTS`]: its link, or why not.
pub async fn upload(host: usize, path: &Path) -> Result<String, String> {
    let (_, largest, time) = *HOSTS.get(host).ok_or("Unknown host.")?;
    let client = client().ok_or("BACKCORD couldn't start the upload.")?;
    let size = tokio::fs::metadata(path)
        .await
        .map_err(|_| "BACKCORD couldn't read the file.")?
        .len();
    if size > largest {
        return Err(format!(
            "The file is larger than this host takes ({} MB).",
            largest / 1024 / 1024
        ));
    }
    let boundary = boundary(size);
    let mut fields = vec![("reqtype", "fileupload")];
    if let Some(time) = time {
        fields.push(("time", time));
    }
    let body = form_from(&boundary, &fields, "fileToUpload", path, size).await?;
    let answer = client
        .post(if time.is_some() { LITTERBOX } else { CATBOX })
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await
        .map_err(|_| "The host couldn't be reached.".to_owned())?;
    let status = answer.status();
    let text = answer.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("The host refused the file ({}).", status.as_u16()));
    }
    link_from(&text, time.is_some()).ok_or_else(|| "The host didn't give a link.".to_owned())
}

/// A host of one's own (Zipline, or any that takes a file in a form, as
/// ShareX's custom uploaders do): where the form goes, the Authorization
/// header's value (none when empty), the file's field, and where the link
/// is in the JSON answer, as a dotted path (`files.0.url`); with none,
/// the answer is the link.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomHost {
    pub url: String,
    pub token: String,
    pub field: String,
    pub link: String,
}

/// What Settings fills a new custom host with: Zipline's.
pub const CUSTOM_FIELD: &str = "file";
pub const CUSTOM_LINK: &str = "files.0.url";

/// The largest file sent to a custom host.
const CUSTOM_LARGEST: u64 = 2 * 1024 * 1024 * 1024;

/// The link in a custom host's answer, at `path` in its JSON (Zipline 3's
/// `files.0` is the link itself, so a path ending on a string a step
/// early is taken too), or the whole answer when `path` is empty.
pub fn link_in(answer: &str, path: &str) -> Option<String> {
    let web = |link: &str| {
        (link.starts_with("https://") || link.starts_with("http://"))
            && !link.contains(char::is_whitespace)
    };
    let path = path.trim();
    if path.is_empty() {
        let link = answer.trim();
        return web(link).then(|| link.to_owned());
    }
    let value: serde_json::Value = serde_json::from_str(answer).ok()?;
    let mut at = &value;
    for step in path.split('.') {
        if let Some(link) = at.as_str() {
            return web(link).then(|| link.to_owned());
        }
        at = match step.parse::<usize>() {
            Ok(index) => at.get(index)?,
            Err(_) => at.get(step)?,
        };
    }
    at.as_str().filter(|link| web(link)).map(str::to_owned)
}

/// Uploads `path` to the custom `host`: its link, or why not.
pub async fn upload_custom(host: &CustomHost, path: &Path) -> Result<String, String> {
    let url = host.url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("The host's upload address must start with https://.".to_owned());
    }
    let client = client().ok_or("BACKCORD couldn't start the upload.")?;
    let size = tokio::fs::metadata(path)
        .await
        .map_err(|_| "BACKCORD couldn't read the file.")?
        .len();
    if size > CUSTOM_LARGEST {
        return Err("The file is larger than 2 GB.".to_owned());
    }
    let boundary = boundary(size);
    let field = match host.field.trim() {
        "" => CUSTOM_FIELD,
        field => field,
    };
    let body = form_from(&boundary, &[], field, path, size).await?;
    let mut request = client
        .post(url)
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body);
    if !host.token.trim().is_empty() {
        request = request.header(reqwest::header::AUTHORIZATION, host.token.trim());
    }
    let answer = request
        .send()
        .await
        .map_err(|_| "The host couldn't be reached.".to_owned())?;
    let status = answer.status();
    let text = answer.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("The host refused the file ({}).", status.as_u16()));
    }
    link_in(&text, &host.link).ok_or_else(|| "The host didn't give a link.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_form_carries_the_fields_and_the_file_and_only_host_links_are_taken() {
        let body = form("b", &[("reqtype", "fileupload")], "a\"b.zip", b"DATA");
        let text = String::from_utf8(body).unwrap();
        assert!(text.starts_with(
            "--b\r\nContent-Disposition: form-data; name=\"reqtype\"\r\n\r\nfileupload\r\n"
        ));
        assert!(text.contains("filename=\"a_b.zip\""));
        assert!(text.ends_with("DATA\r\n--b--\r\n"));
        assert_eq!(
            link_from(" https://files.catbox.moe/abc.zip\n", false).as_deref(),
            Some("https://files.catbox.moe/abc.zip")
        );
        assert_eq!(link_from("https://evil.example/x", false), None);
        assert_eq!(link_from("https://files.catbox.moe/abc.zip", true), None);
        assert!(link_from("https://litter.catbox.moe/x.7z", true).is_some());
    }

    #[test]
    fn a_custom_hosts_link_is_found_where_its_path_says() {
        let zipline4 = r#"{"files":[{"id":"a","url":"https://z.example/u/a.png"}]}"#;
        assert_eq!(
            link_in(zipline4, "files.0.url").as_deref(),
            Some("https://z.example/u/a.png")
        );
        // Zipline 3 answers the link itself at files.0.
        let zipline3 = r#"{"files":["https://z.example/u/b.png"]}"#;
        assert_eq!(
            link_in(zipline3, "files.0.url").as_deref(),
            Some("https://z.example/u/b.png")
        );
        assert_eq!(
            link_in(" https://x.example/c\n", "").as_deref(),
            Some("https://x.example/c")
        );
        assert_eq!(link_in(r#"{"url":"javascript:x"}"#, "url"), None);
        assert_eq!(link_in("not json", "url"), None);
        let body = String::from_utf8(form_with("b", &[], "file", "a.png", b"D")).unwrap();
        assert!(body.contains("name=\"file\"; filename=\"a.png\""));
    }

    #[tokio::test]
    async fn a_file_read_into_the_form_is_the_same_form() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.png");
        std::fs::write(&path, b"DATA").unwrap();
        let read = form_from("b", &[("reqtype", "fileupload")], "file", &path, 4)
            .await
            .unwrap();
        assert_eq!(
            read,
            form_with("b", &[("reqtype", "fileupload")], "file", "a.png", b"DATA")
        );
    }
}
