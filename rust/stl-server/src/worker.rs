//! `stl-server worker --server URL [--data-dir DIR] [--name NAME]`: a compute
//! worker for a remote server (see `crate::workers`). It opens no library: it
//! loads the CLIP encoder and the AI tagger's model from DIR's components
//! (`onnxruntime`, `models/`, `ai/`, as a library's Maintenance installs them),
//! connects to the server with the session token in `STL_WORKER_TOKEN`, and
//! answers its requests until stopped, reconnecting when the connection drops.
//! A refused token ends it (exit code 2), so the desktop app can ask for a new one.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use stl_core::control::Control;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message};

use crate::Config;
use crate::ai::{AiRuntime, Prompt};
use crate::library_settings::AI_AT_ONCE_MAX;
use crate::tools::Tools;
use crate::workers::{ChatInfo, ClipInfo, Hello, MAX_MESSAGE, ToServer, ToWorker, b64, unb64, sha256_file};

/// Without a frame (the server pings every 30 s) the connection is dead.
const SILENCE: Duration = Duration::from_secs(90);
const MAX_BACKOFF: Duration = Duration::from_secs(60);

/// Why a session ended.
pub enum Ended {
    /// The server refused the token: stop.
    Refused(String),
    /// Anything else: connect again.
    Retry(String),
}

/// What this machine computes with.
pub struct Engines {
    config: Config,
    tools: Tools,
    ai: Arc<AiRuntime>,
    hello: Hello,
}

impl Engines {
    /// Load the encoder (hashing its file) and check the tagger's model.
    pub fn load(config: Config, name: String) -> Engines {
        let tools = Tools::default();
        let clip = tools.embedder(&config).and_then(|e| match sha256_file(&e.model) {
            Ok(sha256) => Some(ClipInfo { sha256, provider: e.provider.to_string() }),
            Err(err) => {
                tracing::warn!("cannot read {}: {err}", e.model.display());
                None
            }
        });
        let ai: Arc<AiRuntime> = Arc::default();
        let status = ai.status(&config);
        if !status.available {
            tracing::info!("AI tagger unavailable here: {}", status.detail);
        }
        let chat = status.available.then(|| ChatInfo { model: status.model.clone() });
        let hello = Hello { name, version: stl_core::VERSION.to_string(), clip, chat };
        Engines { config, tools, ai, hello }
    }

    /// What this worker offers, sent when it connects.
    pub fn hello(&self) -> &Hello {
        &self.hello
    }

    /// Answer one request (blocking). What the server sends is not trusted: images
    /// reach the model only as this worker's own JPEGs ([`chat_images`]), and the
    /// tokens and the questions at once asked for are bounded.
    pub fn answer(&self, msg: ToWorker) -> Option<ToServer> {
        match msg {
            ToWorker::Welcome { .. } => None,
            ToWorker::Embed { id, images } => Some(match self.tools.embedder(&self.config) {
                None => ToServer::Error { id, message: "no CLIP encoder on this worker".into() },
                Some(e) => {
                    let images: Vec<Vec<u8>> = images.iter().map(|s| unb64(s).unwrap_or_default()).collect();
                    let vectors = e.embed(&images).into_iter().map(|v| v.map(|v| b64(&v))).collect();
                    ToServer::Vectors { id, vectors }
                }
            }),
            ToWorker::Chat { id, images, prompt, max_tokens, temperature, at_once } => {
                let images = chat_images(&images);
                let log = |line: String| tracing::info!("{line}");
                let at_once = at_once.clamp(1, AI_AT_ONCE_MAX);
                let p = Prompt { images: &images, text: &prompt, max_tokens: max_tokens.min(MAX_TOKENS), temperature, at_once };
                Some(match self.ai.ask(&self.config, &Control::new(), &log, p) {
                    Ok(text) => ToServer::Text { id, text },
                    Err(message) => ToServer::Error { id, message },
                })
            }
        }
    }
}

/// The longest side of an image this worker gives its model.
const CHAT_IMAGE_MAX: u32 = 2048;

/// The most tokens a request may ask of the model (the tagger asks for a few hundred).
const MAX_TOKENS: u32 = 1024;

/// A chat's images as this worker's model gets them: each decoded by the Rust
/// decoders, with their limits, and encoded again as a JPEG of at most
/// [`CHAT_IMAGE_MAX`] pixels a side. `llama-server` decodes images in C, and any
/// server the desktop app connects to can start a worker for itself, so only
/// images this worker made reach it; the others (not base64, not an image that
/// decodes) are left out.
fn chat_images(images: &[String]) -> Vec<Vec<u8>> {
    images
        .iter()
        .filter_map(|s| unb64(s).ok())
        .filter_map(|raw| stl_core::thumbnail::make_thumbnail(&raw, CHAT_IMAGE_MAX, false).ok())
        .collect()
}

/// `ws(s)://host/api/workers/connect` for a server's `http(s)://host/`.
pub fn connect_url(server: &str) -> Result<String, String> {
    let s = server.trim().trim_end_matches('/');
    let rest = if let Some(r) = s.strip_prefix("https://") {
        format!("wss://{r}")
    } else if let Some(r) = s.strip_prefix("http://") {
        format!("ws://{r}")
    } else {
        return Err(format!("{server:?} is not an http(s) server address"));
    };
    Ok(format!("{rest}/api/workers/connect"))
}

/// This machine's name.
fn host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "worker".into())
}

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// The WebSocket to the server, signed in with `token`; a refused token ends the worker.
async fn connect(url: &str, token: &str) -> Result<Socket, Ended> {
    let mut req = url.into_client_request().map_err(|e| Ended::Refused(format!("{url}: {e}")))?;
    let auth = format!("Bearer {token}").parse().map_err(|_| Ended::Refused("the token is not valid text".into()))?;
    req.headers_mut().insert("authorization", auth);
    let config = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
    match tokio_tungstenite::connect_async_with_config(req, Some(config), true).await {
        Ok((ws, _)) => Ok(ws),
        Err(tungstenite::Error::Http(resp)) if matches!(resp.status().as_u16(), 401 | 403) => {
            Err(Ended::Refused(format!("the server refused the worker's session ({}); turn the worker on again", resp.status())))
        }
        Err(e) => Err(Ended::Retry(format!("cannot connect to {url}: {e}"))),
    }
}

/// What a message from the server asks of the worker.
enum Incoming {
    Request(ToWorker),
    /// The server closed the session.
    Closed,
    /// Nothing to answer: a ping, the welcome (logged), or an unreadable message (logged).
    Nothing,
}

fn classify(msg: Message) -> Incoming {
    let text = match msg {
        Message::Text(t) => t,
        Message::Close(_) => return Incoming::Closed,
        _ => return Incoming::Nothing, // pings are answered by tungstenite
    };
    let msg: ToWorker = match serde_json::from_str(&text) {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!("unreadable message from the server: {e}");
            return Incoming::Nothing;
        }
    };
    if let ToWorker::Welcome { clip, chat, note } = &msg {
        tracing::info!(clip, chat, "connected to the server");
        if let Some(n) = note {
            tracing::warn!("{n}");
        }
        return Incoming::Nothing;
    }
    Incoming::Request(msg)
}

/// One connection: hello, then requests until it drops.
pub async fn session(url: &str, token: &str, engines: &Arc<Engines>) -> Result<(), Ended> {
    let ws = connect(url, token).await?;
    let (mut sink, mut stream) = ws.split();
    let hello = serde_json::to_string(&ToServer::Hello(engines.hello.clone())).unwrap_or_default();
    sink.send(Message::Text(hello.into())).await.map_err(|e| Ended::Retry(e.to_string()))?;
    let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<ToServer>();
    loop {
        tokio::select! {
            out = out_rx.recv() => {
                let Some(msg) = out else { continue };
                let text = serde_json::to_string(&msg).unwrap_or_default();
                sink.send(Message::Text(text.into())).await.map_err(|e| Ended::Retry(e.to_string()))?;
            }
            incoming = tokio::time::timeout(SILENCE, stream.next()) => {
                let msg = match incoming {
                    Err(_) => return Err(Ended::Retry("no word from the server; reconnecting".into())),
                    Ok(None) => return Ok(()),
                    Ok(Some(Err(e))) => return Err(Ended::Retry(e.to_string())),
                    Ok(Some(Ok(m))) => m,
                };
                let msg = match classify(msg) {
                    Incoming::Request(m) => m,
                    Incoming::Closed => return Ok(()),
                    Incoming::Nothing => continue,
                };
                let (engines, tx) = (Arc::clone(engines), out_tx.clone());
                tokio::task::spawn_blocking(move || {
                    if let Some(reply) = engines.answer(msg) {
                        let _ = tx.send(reply);
                    }
                });
            }
        }
    }
}

/// Parse the arguments and serve until the token is refused.
const USAGE: &str = "usage: stl-server worker --server URL [--data-dir DIR] [--name NAME] (token in STL_WORKER_TOKEN)";

/// `--server` and `--name`, and the arguments left for [`Config::load`].
fn parse_args(args: &[String]) -> Result<(String, Option<String>, Vec<String>), &'static str> {
    let (mut server, mut name, mut rest) = (None, None, Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--server" => server = Some(it.next().ok_or(USAGE)?.clone()),
            "--name" => name = Some(it.next().ok_or(USAGE)?.clone()),
            _ => rest.push(a.clone()),
        }
    }
    Ok((server.ok_or(USAGE)?, name, rest))
}

/// Run `stl-server worker` until it is stopped, connecting again after a lost connection.
pub async fn run(args: &[String]) -> Result<(), String> {
    let usage = USAGE;
    let (server, name, rest) = parse_args(args)?;
    let url = connect_url(&server)?;
    let token = std::env::var("STL_WORKER_TOKEN").ok().filter(|t| !t.is_empty()).ok_or(usage)?;
    let config = Config::load(&rest)?;
    tracing::info!(data_dir = %config.data_dir.display(), "loading the compute engines");
    let name = name.unwrap_or_else(host_name);
    let engines = Arc::new(tokio::task::spawn_blocking(move || Engines::load(config, name)).await.map_err(|e| e.to_string())?);
    match (&engines.hello.clip, &engines.hello.chat) {
        (None, None) => return Err("nothing to compute here: install ONNX Runtime and the CLIP encoder, or the AI tagger, into the data directory".into()),
        (clip, chat) => tracing::info!(
            clip = clip.as_ref().map(|c| c.provider.as_str()).unwrap_or("none"),
            tagger = chat.is_some(),
            "compute worker ready"
        ),
    }
    let mut backoff = Duration::from_secs(1);
    loop {
        tracing::info!("connecting to {url}");
        match session(&url, &token, &engines).await {
            Ok(()) => {
                tracing::info!("the server closed the connection");
                backoff = Duration::from_secs(1);
            }
            Err(Ended::Refused(e)) => return Err(e),
            Err(Ended::Retry(e)) => tracing::warn!("{e}"),
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_addresses() {
        assert_eq!(connect_url("http://nas:8770/").unwrap(), "ws://nas:8770/api/workers/connect");
        assert_eq!(connect_url("https://stl.example.org").unwrap(), "wss://stl.example.org/api/workers/connect");
        assert!(connect_url("nas:8770").is_err());
    }

    #[test]
    fn messages_from_the_server() {
        let text = |m: &ToWorker| Message::Text(serde_json::to_string(m).unwrap().into());
        let embed = ToWorker::Embed { id: 7, images: vec![b64(b"img")] };
        assert!(matches!(classify(text(&embed)), Incoming::Request(ToWorker::Embed { id: 7, .. })));
        assert!(matches!(classify(Message::Close(None)), Incoming::Closed));
        assert!(matches!(classify(Message::Ping(Default::default())), Incoming::Nothing));
        assert!(matches!(classify(text(&ToWorker::Welcome { clip: true, chat: false, note: None })), Incoming::Nothing), "logged, not answered");
        assert!(matches!(classify(Message::Text("not json".into())), Incoming::Nothing));
    }

    #[test]
    fn arguments() {
        let args = |a: &[&str]| parse_args(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let (server, name, rest) = args(&["--data-dir", "D", "--server", "http://nas:8770", "--name", "pc"]).unwrap();
        assert_eq!((server.as_str(), name.as_deref(), rest), ("http://nas:8770", Some("pc"), vec!["--data-dir".to_string(), "D".to_string()]));
        assert!(args(&["--name", "pc"]).is_err(), "--server is needed");
        assert!(args(&["--server"]).is_err(), "and its value");
    }

    /// A PNG of `w` by `h` pixels.
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(w, h, image::Rgb([200, 30, 90])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn only_images_this_worker_encoded_reach_the_model() {
        let sent = [b64(&png(40, 30)), b64(b"img"), "not base64".into(), b64(&png(5000, 100))];
        let images = chat_images(&sent);
        assert_eq!(images.len(), 2, "what does not decode never reaches the prompt");
        for (img, size) in images.iter().zip([(40, 30), (CHAT_IMAGE_MAX, 41)]) {
            assert!(img.starts_with(&[0xff, 0xd8]), "a JPEG of the worker's own");
            let mut jpeg = jpeg_decoder::Decoder::new(std::io::Cursor::new(img));
            jpeg.decode().unwrap();
            let info = jpeg.info().unwrap();
            assert_eq!((u32::from(info.width), u32::from(info.height)), size);
        }
    }

    #[test]
    fn a_server_from_before_several_questions_at_once_is_understood() {
        let sent = r#"{"type": "chat", "id": 7, "images": [], "prompt": "tags?", "max_tokens": 120, "temperature": 0.2}"#;
        let chat = ToWorker::Chat { id: 7, images: vec![], prompt: "tags?".into(), max_tokens: 120, temperature: 0.2, at_once: 0 };
        assert_eq!(serde_json::from_str::<ToWorker>(sent).unwrap(), chat);
    }

    /// Without its components a worker refuses each request with an error; with a
    /// model server (`ai.url`) it answers chats with the model's text, sent only
    /// the images it encoded itself and at most [`MAX_TOKENS`].
    #[tokio::test(flavor = "multi_thread")]
    async fn answers() {
        static ASKED: std::sync::Mutex<Vec<serde_json::Value>> = std::sync::Mutex::new(Vec::new());
        async fn completions(axum::Json(body): axum::Json<serde_json::Value>) -> axum::Json<serde_json::Value> {
            ASKED.lock().unwrap().push(body);
            axum::Json(serde_json::json!({"choices": [{"message": {"role": "assistant", "content": "a dragon"}}]}))
        }
        let app = axum::Router::new().route("/v1/chat/completions", axum::routing::post(completions));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let dir = tempfile::tempdir().unwrap();
        let config = Config::resolve(&["--data-dir".into(), dir.path().to_string_lossy().into_owned()], |_| None).unwrap();
        let chat = |id| ToWorker::Chat {
            id,
            images: vec![b64(b"img"), "not base64".into(), b64(&png(8, 8))],
            prompt: "tags?".into(),
            max_tokens: 100_000,
            temperature: 0.1,
            at_once: 0,
        };
        let replies = tokio::task::spawn_blocking(move || {
            let bare = Engines::load(config.clone(), "pc".into());
            assert!(bare.hello().clip.is_none() && bare.hello().chat.is_none(), "nothing to offer");
            assert!(bare.answer(ToWorker::Welcome { clip: false, chat: false, note: None }).is_none());
            let embed = bare.answer(ToWorker::Embed { id: 1, images: vec![b64(b"img")] });
            let unanswered = bare.answer(chat(2));
            let mut config = config;
            config.ai.url = Some(url);
            (embed, unanswered, Engines::load(config, "pc".into()).answer(chat(3)))
        })
        .await
        .unwrap();
        assert!(matches!(replies.0, Some(ToServer::Error { id: 1, message }) if message == "no CLIP encoder on this worker"));
        assert!(matches!(replies.1, Some(ToServer::Error { id: 2, .. })));
        assert!(matches!(replies.2, Some(ToServer::Text { id: 3, text }) if text == "a dragon"));
        let asked = ASKED.lock().unwrap();
        let [body] = asked.as_slice() else { panic!("{asked:?}") };
        assert_eq!(body["max_tokens"], MAX_TOKENS);
        let urls: Vec<&str> = body["messages"][0]["content"].as_array().unwrap().iter().filter_map(|c| c["image_url"]["url"].as_str()).collect();
        assert_eq!(urls.len(), 1, "only the image that decodes");
        let jpeg = unb64(urls[0].strip_prefix("data:image/jpeg;base64,").unwrap()).unwrap();
        assert!(jpeg.starts_with(&[0xff, 0xd8]) && jpeg != png(8, 8));
    }
}
