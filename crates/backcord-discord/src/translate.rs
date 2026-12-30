//! Translating text with a service the person chose in Settings' Language:
//! a LibreTranslate server (its address, and a key if it asks for one),
//! DeepL's API or Google Cloud Translation's, each with the person's own
//! key. Nothing goes to any of them until one is chosen there. The key
//! goes in a header or the request's body, never in the address, and is
//! kept out of the logs and of what a failure says. Requests go through
//! the proxy and the encrypted DNS Security sets (`net::configure`),
//! except to a LibreTranslate on this computer. See "Translating messages"
//! in docs/client/timeline.md.

use std::{sync::OnceLock, time::Duration};

use reqwest::Client;
use serde_json::{Value, json};

const TIMEOUT: Duration = Duration::from_secs(20);
const DEEPL: &str = "https://api.deepl.com/v2/translate";
/// DeepL API Free's, whose keys end in `:fx`.
const DEEPL_FREE: &str = "https://api-free.deepl.com/v2/translate";
const GOOGLE: &str = "https://translation.googleapis.com/language/translate/v2";

/// The languages text may be translated into, as Settings lists them: each
/// one's code (ISO 639-1) and its name in itself.
pub const LANGUAGES: [(&str, &str); 16] = [
    ("en", "English"),
    ("it", "Italiano"),
    ("es", "Español"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("pt", "Português"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("sv", "Svenska"),
    ("tr", "Türkçe"),
    ("ru", "Русский"),
    ("uk", "Українська"),
    ("ar", "العربية"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("zh", "中文"),
];

/// Where text goes to be translated, with what the person gave for it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Service {
    /// A LibreTranslate server: its address (`https://libretranslate.com`,
    /// `http://localhost:5000`), and its API key, empty for none.
    LibreTranslate {
        url: String,
        key: String,
    },
    DeepL {
        key: String,
    },
    Google {
        key: String,
    },
}

/// Never the key.
impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Text translated, and the language the service found it was in, by its
/// code in lower case, when it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Translated {
    pub text: String,
    pub from: Option<String>,
}

/// Why a translation didn't come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// LibreTranslate's address isn't an `http://` or `https://` one.
    Address,
    /// The service couldn't be reached, or didn't answer in time.
    Unreachable,
    TimedOut,
    /// The key was refused, or the service wants one.
    Key,
    /// The account's quota is used up.
    Quota,
    /// Too many requests for now.
    Busy,
    /// Another refusal: its HTTP status and what the service said, the key
    /// taken out.
    Refused(u16, String),
    /// An answer that isn't a translation.
    Unreadable,
}

/// A request to a service, as made before it's sent.
#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub url: String,
    /// The headers besides `Content-Type`, which is JSON.
    pub headers: Vec<(&'static str, String)>,
    pub body: Value,
}

impl Service {
    /// Its name, as Settings shows it.
    pub fn name(&self) -> &'static str {
        match self {
            Service::LibreTranslate { .. } => "LibreTranslate",
            Service::DeepL { .. } => "DeepL",
            Service::Google { .. } => "Google Translate",
        }
    }

    fn key(&self) -> &str {
        match self {
            Service::LibreTranslate { key, .. }
            | Service::DeepL { key }
            | Service::Google { key } => key.trim(),
        }
    }

    /// The request translating `text` into the language `target` (a code
    /// of [`LANGUAGES`]), the language it's in left for the service to find.
    pub fn request(&self, text: &str, target: &str) -> Result<Request, Failure> {
        let key = self.key();
        match self {
            Service::LibreTranslate { url, .. } => {
                let url = url.trim().trim_end_matches('/');
                let parsed = reqwest::Url::parse(url).map_err(|_| Failure::Address)?;
                if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
                    return Err(Failure::Address);
                }
                let url = if url.ends_with("/translate") {
                    url.to_owned()
                } else {
                    format!("{url}/translate")
                };
                let mut body = json!({
                    "q": text,
                    "source": "auto",
                    "target": libre_code(target),
                    "format": "text",
                });
                if !key.is_empty() {
                    body["api_key"] = json!(key);
                }
                Ok(Request {
                    url,
                    headers: Vec::new(),
                    body,
                })
            }
            Service::DeepL { .. } => Ok(Request {
                url: if key.ends_with(":fx") {
                    DEEPL_FREE
                } else {
                    DEEPL
                }
                .to_owned(),
                headers: vec![("Authorization", format!("DeepL-Auth-Key {key}"))],
                body: json!({"text": [text], "target_lang": deepl_code(target)}),
            }),
            Service::Google { .. } => Ok(Request {
                url: GOOGLE.to_owned(),
                headers: vec![("X-goog-api-key", key.to_owned())],
                body: json!({
                    "q": text,
                    "target": if target == "zh" { "zh-CN" } else { target },
                    "format": "text",
                }),
            }),
        }
    }

    /// The service's answer, with its HTTP status, read.
    pub fn read(&self, status: u16, body: &str) -> Result<Translated, Failure> {
        let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        let said = |value: &Value| -> String {
            let said = match self {
                Service::LibreTranslate { .. } => value["error"].as_str(),
                Service::DeepL { .. } => value["message"].as_str(),
                Service::Google { .. } => value["error"]["message"].as_str(),
            }
            .unwrap_or_default();
            let key = self.key();
            let said = if key.is_empty() {
                said.to_owned()
            } else {
                said.replace(key, "…")
            };
            said.chars().take(300).collect()
        };
        if !(200..300).contains(&status) {
            let message = said(&value);
            return Err(match (self, status) {
                (Service::DeepL { .. }, 456) => Failure::Quota,
                (Service::DeepL { .. }, 529) | (_, 429) => Failure::Busy,
                (Service::DeepL { .. } | Service::LibreTranslate { .. }, 403) | (_, 401) => {
                    Failure::Key
                }
                (Service::Google { .. }, 400) if message.contains("API key") => Failure::Key,
                (Service::LibreTranslate { .. }, 400)
                    if message.to_ascii_lowercase().contains("api key")
                        || message.to_ascii_lowercase().contains("api_key") =>
                {
                    Failure::Key
                }
                _ => Failure::Refused(status, message),
            });
        }
        let (text, from) = match self {
            Service::LibreTranslate { .. } => (
                value["translatedText"].as_str(),
                value["detectedLanguage"]["language"].as_str(),
            ),
            Service::DeepL { .. } => {
                let first = &value["translations"][0];
                (
                    first["text"].as_str(),
                    first["detected_source_language"].as_str(),
                )
            }
            Service::Google { .. } => {
                let first = &value["data"]["translations"][0];
                (
                    first["translatedText"].as_str(),
                    first["detectedSourceLanguage"].as_str(),
                )
            }
        };
        let text = text.ok_or(Failure::Unreadable)?;
        Ok(Translated {
            text: text.to_owned(),
            from: from
                .filter(|from| !from.is_empty())
                .map(str::to_ascii_lowercase),
        })
    }
}

/// LibreTranslate's code for a language: Chinese is `zh-Hans` there.
fn libre_code(target: &str) -> &str {
    if target == "zh" { "zh-Hans" } else { target }
}

/// DeepL's code for a language: upper case, English as American English,
/// Portuguese as Brazil's, Chinese as Simplified, as DeepL wants a variant
/// for those.
fn deepl_code(target: &str) -> String {
    match target {
        "en" => "EN-US".to_owned(),
        "pt" => "PT-BR".to_owned(),
        "zh" => "ZH-HANS".to_owned(),
        other => other.to_ascii_uppercase(),
    }
}

/// Translates `text` into `target` (a code of [`LANGUAGES`]) with
/// `service`.
pub async fn translate(service: &Service, text: &str, target: &str) -> Result<Translated, Failure> {
    let request = service.request(text, target)?;
    let result = match send(&request).await {
        Ok((status, body)) => service.read(status, &body),
        Err(failure) => Err(failure),
    };
    if let Err(failure) = &result {
        tracing::warn!(service = service.name(), ?failure, "translation failed");
    }
    result
}

/// The most read of a service's answer.
const MOST: usize = 1024 * 1024;

/// Sends `request`: its answer's status and body.
async fn send(request: &Request) -> Result<(u16, String), Failure> {
    let local =
        reqwest::Url::parse(&request.url).is_ok_and(|url| crate::net::on_this_computer(&url));
    let client = client(local).ok_or(Failure::Unreachable)?;
    let mut asked = client
        .post(&request.url)
        .header("Content-Type", "application/json")
        .body(request.body.to_string());
    for (name, value) in &request.headers {
        asked = asked.header(*name, value);
    }
    let failed = |error: reqwest::Error| {
        if error.is_timeout() {
            Failure::TimedOut
        } else {
            Failure::Unreachable
        }
    };
    let answer = asked.send().await.map_err(failed)?;
    let status = answer.status().as_u16();
    let body = crate::file_fetch::read(answer, MOST)
        .await
        .map_err(|unread| match unread {
            crate::file_fetch::Unread::TooLarge => Failure::Unreadable,
            crate::file_fetch::Unread::Failed(error) => failed(error),
        })?;
    Ok((status, String::from_utf8_lossy(&body).into_owned()))
}

/// The client translations go through: through the proxy and the encrypted
/// DNS, or straight for a server on this computer, which a proxy elsewhere
/// couldn't reach, and which can't send the text on to another computer
/// around the proxy. Made once each.
fn client(local: bool) -> Option<&'static Client> {
    static REMOTE: OnceLock<Option<Client>> = OnceLock::new();
    static LOCAL: OnceLock<Option<Client>> = OnceLock::new();
    let make = |builder: reqwest::ClientBuilder| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        builder
            .user_agent("BACKCORD")
            .connect_timeout(TIMEOUT)
            .timeout(TIMEOUT)
            .build()
            .ok()
    };
    if local {
        LOCAL
            .get_or_init(|| make(crate::net::here_client()))
            .as_ref()
    } else {
        REMOTE
            .get_or_init(|| make(crate::net::configure(Client::builder())))
            .as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    fn libre(url: &str, key: &str) -> Service {
        Service::LibreTranslate {
            url: url.into(),
            key: key.into(),
        }
    }

    #[test]
    fn each_service_is_asked_as_its_api_says() {
        let asked = libre("https://libre.example/", "")
            .request("ciao", "en")
            .unwrap();
        assert_eq!(asked.url, "https://libre.example/translate");
        assert!(asked.headers.is_empty());
        assert_eq!(
            asked.body,
            json!({"q": "ciao", "source": "auto", "target": "en", "format": "text"})
        );
        let asked = libre("http://localhost:5000/translate", " k1 ")
            .request("ciao", "zh")
            .unwrap();
        assert_eq!(asked.url, "http://localhost:5000/translate");
        assert_eq!(asked.body["api_key"], "k1");
        assert_eq!(asked.body["target"], "zh-Hans");

        let free = Service::DeepL {
            key: "abc:fx".into(),
        }
        .request("ciao", "en")
        .unwrap();
        assert_eq!(free.url, DEEPL_FREE);
        assert_eq!(
            free.headers,
            vec![("Authorization", "DeepL-Auth-Key abc:fx".to_owned())]
        );
        assert_eq!(free.body, json!({"text": ["ciao"], "target_lang": "EN-US"}));
        let pro = Service::DeepL { key: "abc".into() }
            .request("ciao", "it")
            .unwrap();
        assert_eq!(pro.url, DEEPL);
        assert_eq!(pro.body["target_lang"], "IT");

        let google = Service::Google { key: "g".into() }
            .request("ciao", "de")
            .unwrap();
        assert_eq!(google.url, GOOGLE);
        assert!(!google.url.contains("key"), "no key in the address");
        assert_eq!(google.headers, vec![("X-goog-api-key", "g".to_owned())]);
        assert_eq!(
            google.body,
            json!({"q": "ciao", "target": "de", "format": "text"})
        );
    }

    #[test]
    fn a_libretranslate_address_must_be_a_web_one() {
        for url in ["", "libre.example", "ftp://libre.example", "file:///etc"] {
            assert_eq!(
                libre(url, "").request("x", "en"),
                Err(Failure::Address),
                "{url}"
            );
        }
    }

    #[test]
    fn answers_and_refusals_read_as_each_service_gives_them() {
        let read = libre("https://l.example", "").read(
            200,
            r#"{"translatedText":"hello","detectedLanguage":{"confidence":90,"language":"it"}}"#,
        );
        assert_eq!(
            read,
            Ok(Translated {
                text: "hello".into(),
                from: Some("it".into())
            })
        );
        let deepl = Service::DeepL {
            key: "secret".into(),
        };
        assert_eq!(
            deepl.read(
                200,
                r#"{"translations":[{"detected_source_language":"IT","text":"hello"}]}"#
            ),
            Ok(Translated {
                text: "hello".into(),
                from: Some("it".into())
            })
        );
        assert_eq!(deepl.read(403, ""), Err(Failure::Key));
        assert_eq!(deepl.read(456, "{}"), Err(Failure::Quota));
        assert_eq!(deepl.read(429, ""), Err(Failure::Busy));
        assert_eq!(
            deepl.read(400, r#"{"message":"Bad request for secret"}"#),
            Err(Failure::Refused(400, "Bad request for …".into())),
            "the key never shows"
        );
        assert_eq!(deepl.read(200, "<html>"), Err(Failure::Unreadable));

        let google = Service::Google {
            key: "g-key".into(),
        };
        assert_eq!(
            google.read(
                200,
                r#"{"data":{"translations":[{"translatedText":"hello","detectedSourceLanguage":"it"}]}}"#
            ),
            Ok(Translated {
                text: "hello".into(),
                from: Some("it".into())
            })
        );
        assert_eq!(
            google.read(
                400,
                r#"{"error":{"code":400,"message":"API key not valid. Please pass a valid API key."}}"#
            ),
            Err(Failure::Key)
        );
        assert_eq!(
            google.read(
                403,
                r#"{"error":{"code":403,"message":"Cloud Translation API has not been used"}}"#
            ),
            Err(Failure::Refused(
                403,
                "Cloud Translation API has not been used".into()
            ))
        );
        assert_eq!(
            libre("https://l.example", "").read(400, r#"{"error":"Invalid API key"}"#),
            Err(Failure::Key)
        );
    }

    #[test]
    fn the_key_never_shows_in_debug() {
        let service = Service::DeepL {
            key: "very-secret".into(),
        };
        assert!(!format!("{service:?}").contains("very-secret"));
    }

    /// A LibreTranslate on this computer that answers each request with
    /// `answer`, keeping the requests' heads and bodies.
    async fn fake_libre(answer: (u16, &'static str)) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let keep = seen.clone();
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut read = Vec::new();
                loop {
                    let mut chunk = [0; 4096];
                    let got = socket.read(&mut chunk).await.unwrap();
                    if got == 0 {
                        break;
                    }
                    read.extend_from_slice(&chunk[..got]);
                    let text = String::from_utf8_lossy(&read).into_owned();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let wanted = head
                            .to_ascii_lowercase()
                            .split("content-length: ")
                            .nth(1)
                            .and_then(|rest| rest.split("\r\n").next()?.trim().parse().ok())
                            .unwrap_or(0usize);
                        if body.len() >= wanted {
                            keep.lock().unwrap().push(text);
                            break;
                        }
                    }
                }
                let (status, body) = answer;
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        (format!("http://127.0.0.1:{}", address.port()), seen)
    }

    /// The client for this computer goes around the proxy, so a server here
    /// that sends the text on elsewhere isn't followed.
    #[tokio::test]
    async fn a_server_here_cant_send_the_text_elsewhere() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = format!("http://{}/translate", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut read = [0; 4096];
            let _ = socket.read(&mut read).await.unwrap();
            socket
                .write_all(
                    b"HTTP/1.1 307 X\r\nLocation: http://elsewhere.invalid/\r\n\
                      Content-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
        });
        let sent = client(true).unwrap().post(host).body("ciao").send().await;
        assert!(sent.unwrap_err().is_redirect());
    }

    #[tokio::test]
    async fn a_libretranslate_on_this_computer_translates() {
        let (url, seen) = fake_libre((
            200,
            r#"{"translatedText":"Hello everyone","detectedLanguage":{"language":"it"}}"#,
        ))
        .await;
        let service = libre(&url, "my-key");
        let translated = translate(&service, "Ciao a tutti", "en").await;
        assert_eq!(
            translated,
            Ok(Translated {
                text: "Hello everyone".into(),
                from: Some("it".into())
            })
        );
        let seen = seen.lock().unwrap();
        let request = seen.first().expect("asked");
        assert!(request.starts_with("POST /translate HTTP/1.1"), "{request}");
        assert!(request.contains(r#""q":"Ciao a tutti""#), "{request}");
        assert!(request.contains(r#""api_key":"my-key""#), "{request}");
        assert!(request.contains(r#""target":"en""#), "{request}");
    }

    #[tokio::test]
    async fn a_refused_key_and_a_server_away_say_so() {
        let (url, _) = fake_libre((403, r#"{"error":"Invalid API key"}"#)).await;
        assert_eq!(
            translate(&libre(&url, "bad"), "x", "en").await,
            Err(Failure::Key)
        );
        // Nothing listens there any more.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        assert_eq!(
            translate(&libre(&format!("http://127.0.0.1:{port}"), ""), "x", "en").await,
            Err(Failure::Unreachable)
        );
    }

    #[tokio::test]
    async fn an_answer_too_large_isnt_read() {
        let long: &'static str = format!(r#"{{"translatedText":"{}"}}"#, "a".repeat(MOST)).leak();
        let (url, _) = fake_libre((200, long)).await;
        assert_eq!(
            translate(&libre(&url, ""), "x", "en").await,
            Err(Failure::Unreadable)
        );
    }
}
