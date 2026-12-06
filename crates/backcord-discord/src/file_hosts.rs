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
fn form(boundary: &str, fields: &[(&str, &str)], name: &str, data: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(data.len() + 512);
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
            "--{boundary}\r\nContent-Disposition: form-data; name=\"fileToUpload\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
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
    let data = tokio::fs::read(path)
        .await
        .map_err(|_| "BACKCORD couldn't read the file.")?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos())
        .unwrap_or_default();
    let boundary = format!("----BACKCORDformboundary{nanos:x}{size:x}");
    let mut fields = vec![("reqtype", "fileupload")];
    if let Some(time) = time {
        fields.push(("time", time));
    }
    let body = form(&boundary, &fields, &name, &data);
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
}
