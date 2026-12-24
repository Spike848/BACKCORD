//! External Upload: a file goes to Catbox (kept) or Litterbox (gone after
//! the time chosen), and its link goes in the message, for files larger
//! than Discord takes. Neither needs an account. Requests go through
//! Security's proxy and encrypted DNS (`net::configure`); the answer must
//! be a link on the host's own domain.

use std::{
    io,
    path::Path,
    pin::Pin,
    sync::OnceLock,
    task::{Context, Poll, ready},
    time::Duration,
};

use bytes::{Bytes, BytesMut};
use http_body::{Frame, SizeHint};
use reqwest::Client;
use tokio::io::{AsyncRead, ReadBuf};

const TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// How much of a file is read, and sent, at a time.
const CHUNK: usize = 64 * 1024;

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

/// [`form_with`] for the file at `path`, of `size` bytes, going as `name`,
/// read as it's sent: a large upload is never in memory whole.
async fn form_from(
    boundary: &str,
    fields: &[(&str, &str)],
    file_field: &str,
    path: &Path,
    name: &str,
    size: u64,
) -> Result<FormBody, String> {
    let name = if name.is_empty() { "file" } else { name };
    let (mut head, mut tail) = (Vec::new(), Vec::new());
    form_head(&mut head, boundary, fields, file_field, name);
    form_tail(&mut tail, boundary);
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|_| "BACKCORD couldn't read the file.")?;
    Ok(FormBody {
        head: head.into(),
        file,
        unread: size,
        tail: tail.into(),
        chunk: BytesMut::new(),
    })
}

/// A form as a request's body: what comes before the file, the file a
/// [`CHUNK`] at a time, and what closes the form.
struct FormBody {
    head: Bytes,
    file: tokio::fs::File,
    /// Of the file's bytes, how many are still to be read. The form's length
    /// is told before it goes, so no more go if the file grows meanwhile, and
    /// one that shrank fails.
    unread: u64,
    tail: Bytes,
    chunk: BytesMut,
}

impl FormBody {
    /// How many bytes are still to go.
    fn length(&self) -> u64 {
        self.head.len() as u64 + self.unread + self.tail.len() as u64
    }
}

impl http_body::Body for FormBody {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
        let this = self.get_mut();
        if !this.head.is_empty() {
            let head = std::mem::take(&mut this.head);
            return Poll::Ready(Some(Ok(Frame::data(head))));
        }
        if this.unread > 0 {
            let most = usize::try_from(this.unread).map_or(CHUNK, |unread| unread.min(CHUNK));
            this.chunk.resize(most, 0);
            let mut room = ReadBuf::new(&mut this.chunk);
            let read = ready!(Pin::new(&mut this.file).poll_read(cx, &mut room));
            let length = room.filled().len();
            return Poll::Ready(Some(match read {
                Ok(()) if length == 0 => Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(()) => {
                    this.unread -= length as u64;
                    Ok(Frame::data(this.chunk.split_to(length).freeze()))
                }
                Err(error) => Err(error),
            }));
        }
        if this.tail.is_empty() {
            return Poll::Ready(None);
        }
        let tail = std::mem::take(&mut this.tail);
        Poll::Ready(Some(Ok(Frame::data(tail))))
    }

    fn is_end_stream(&self) -> bool {
        self.length() == 0
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.length())
    }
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

/// What a host answered, or nothing when it's cut short or longer than a
/// link's answer is, so a host can't fill the memory.
async fn answered(mut answer: reqwest::Response) -> String {
    const LARGEST: usize = 1024 * 1024;
    let mut bytes = Vec::new();
    loop {
        match answer.chunk().await {
            Ok(Some(chunk)) if bytes.len() + chunk.len() <= LARGEST => {
                bytes.extend_from_slice(&chunk);
            }
            Ok(None) => return String::from_utf8_lossy(&bytes).into_owned(),
            Ok(Some(_)) | Err(_) => return String::new(),
        }
    }
}

/// Uploads `path`, as `name`, to the host at `host` of [`HOSTS`]: its link,
/// or why not.
pub async fn upload(host: usize, path: &Path, name: &str) -> Result<String, String> {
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
    let body = form_from(&boundary, &fields, "fileToUpload", path, name, size).await?;
    let answer = client
        .post(if time.is_some() { LITTERBOX } else { CATBOX })
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .header(reqwest::header::CONTENT_LENGTH, body.length())
        .body(reqwest::Body::wrap(body))
        .send()
        .await
        .map_err(|_| "The host couldn't be reached.".to_owned())?;
    let status = answer.status();
    let text = answered(answer).await;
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

/// Uploads `path`, as `name`, to the custom `host`: its link, or why not.
pub async fn upload_custom(host: &CustomHost, path: &Path, name: &str) -> Result<String, String> {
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
    let body = form_from(&boundary, &[], field, path, name, size).await?;
    let mut request = client
        .post(url)
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .header(reqwest::header::CONTENT_LENGTH, body.length())
        .body(reqwest::Body::wrap(body));
    if !host.token.trim().is_empty() {
        request = request.header(reqwest::header::AUTHORIZATION, host.token.trim());
    }
    let answer = request
        .send()
        .await
        .map_err(|_| "The host couldn't be reached.".to_owned())?;
    let status = answer.status();
    let text = answered(answer).await;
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

    /// All that `body` sends.
    async fn sent(mut body: FormBody) -> io::Result<Vec<u8>> {
        use http_body::Body as _;
        let length = body.length();
        let mut all = Vec::new();
        while let Some(frame) = std::future::poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await
        {
            all.extend_from_slice(&frame?.into_data().unwrap());
            assert_eq!(body.size_hint().exact(), Some(length - all.len() as u64));
        }
        assert!(body.is_end_stream());
        Ok(all)
    }

    #[tokio::test]
    async fn a_file_sent_as_it_is_read_is_the_same_form() {
        let fields = [("reqtype", "fileupload")];
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.png");
        // Shorter than a chunk, and several.
        for size in [4, CHUNK * 2 + 5] {
            let data: Vec<u8> = (0..size).map(|at| (at % 251) as u8).collect();
            std::fs::write(&path, &data).unwrap();
            let body = form_from("b", &fields, "file", &path, "a.png", size as u64)
                .await
                .unwrap();
            assert!(
                sent(body).await.unwrap() == form_with("b", &fields, "file", "a.png", &data),
                "{size} bytes"
            );
        }
        // One that grew sends what was told; one that shrank fails.
        std::fs::write(&path, b"DATA").unwrap();
        let grown = form_from("b", &fields, "file", &path, "a.png", 2)
            .await
            .unwrap();
        assert_eq!(
            sent(grown).await.unwrap(),
            form_with("b", &fields, "file", "a.png", b"DA")
        );
        let shrunk = form_from("b", &fields, "file", &path, "a.png", 9)
            .await
            .unwrap();
        assert!(sent(shrunk).await.is_err());
    }

    #[tokio::test]
    async fn a_host_is_told_the_name_given_not_the_files_own() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        const LINK: &str = "https://h.example/a.png";
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Mario Rossi.png");
        std::fs::write(&path, b"DATA").unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = CustomHost {
            url: format!("http://{}/up", listener.local_addr().unwrap()),
            ..CustomHost::default()
        };
        let asked = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut asked = Vec::new();
            let mut chunk = [0; 4096];
            while !asked.ends_with(b"--\r\n") {
                let read = socket.read(&mut chunk).await.unwrap();
                assert!(read > 0, "the form ends");
                asked.extend_from_slice(&chunk[..read]);
            }
            let answer = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{LINK}",
                LINK.len()
            );
            socket.write_all(answer.as_bytes()).await.unwrap();
            String::from_utf8(asked).unwrap()
        });
        let link = upload_custom(&host, &path, "a1b2.png").await;
        assert_eq!(link.as_deref(), Ok(LINK));
        let asked = asked.await.unwrap();
        assert!(asked.contains("filename=\"a1b2.png\""), "{asked}");
        assert!(!asked.contains("Mario"), "{asked}");
    }
}
