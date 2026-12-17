use crate::{mcp, scene::Scene};
use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::hash_map::RandomState,
    fs::File,
    hash::{BuildHasher, Hasher},
    io::{ErrorKind, Read},
    net::TcpStream,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tungstenite::{Error, Message, WebSocket, client::IntoClientRequest, connect, http::HeaderValue, stream::MaybeTlsStream};

const SERVER: &str = "aether-mcp.onrender.com";
const POLL: Duration = Duration::from_secs(1);
const SILENCE: Duration = Duration::from_secs(75);
const LONGEST_WAIT: u64 = 30;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Off,
    Connecting,
    Online,
    Retrying,
}

impl Status {
    fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Connecting,
            2 => Self::Online,
            3 => Self::Retrying,
            _ => Self::Off,
        }
    }
}

fn usable(token: &str) -> bool {
    (24..=128).contains(&token.len()) && token.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn random_token() -> String {
    let mut bytes = [0u8; 16];
    let filled = File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes)).is_ok();
    if !filled {
        for chunk in bytes.chunks_mut(8) {
            let value = RandomState::new().build_hasher().finish().to_le_bytes();
            chunk.copy_from_slice(&value[..chunk.len()]);
        }
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    token: String,
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        let saved = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Self>(&text).ok())
            .filter(|settings| usable(&settings.token));
        saved.unwrap_or_else(|| {
            let fresh = Self { token: random_token() };
            fresh.save(path);
            fresh
        })
    }

    pub fn renew(&mut self, path: &Path) {
        self.token = random_token();
        self.save(path);
    }

    fn save(&self, path: &Path) {
        if let Ok(text) = serde_json::to_string(self) {
            let _ = std::fs::write(path, text);
        }
    }

    fn phone_url(&self) -> String {
        format!("wss://{SERVER}/phone")
    }

    pub fn ai_url(&self) -> String {
        format!("https://{SERVER}/mcp/{}", self.token)
    }
}

#[derive(Default)]
pub struct Link {
    status: Arc<AtomicU8>,
    generation: Arc<AtomicU64>,
}

impl Link {
    pub fn status(&self) -> Status {
        Status::from_code(self.status.load(Ordering::Relaxed))
    }

    pub fn start(&self, settings: Settings, scene: Arc<Mutex<Scene>>, allowed: Arc<AtomicBool>, ctx: Context) {
        let mine = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let worker = Worker {
            settings,
            scene,
            allowed,
            ctx,
            status: self.status.clone(),
            generation: self.generation.clone(),
            mine,
        };
        thread::spawn(move || worker.run());
    }
}

struct Worker {
    settings: Settings,
    scene: Arc<Mutex<Scene>>,
    allowed: Arc<AtomicBool>,
    ctx: Context,
    status: Arc<AtomicU8>,
    generation: Arc<AtomicU64>,
    mine: u64,
}

impl Worker {
    fn alive(&self) -> bool {
        self.allowed.load(Ordering::Relaxed) && self.generation.load(Ordering::Relaxed) == self.mine
    }

    fn set(&self, status: Status) {
        self.status.store(status as u8, Ordering::Relaxed);
        self.ctx.request_repaint();
    }

    fn run(self) {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut wait = 1;
        while self.alive() {
            self.set(Status::Connecting);
            if self.session() {
                wait = 1;
            }
            if !self.alive() {
                break;
            }
            self.set(Status::Retrying);
            for _ in 0..wait {
                if !self.alive() {
                    break;
                }
                thread::sleep(POLL);
            }
            wait = (wait * 2).min(LONGEST_WAIT);
        }
        if self.generation.load(Ordering::Relaxed) == self.mine {
            self.set(Status::Off);
        }
    }

    fn session(&self) -> bool {
        let url = self.settings.phone_url();
        let Ok(mut request) = url.as_str().into_client_request() else {
            return false;
        };
        let Ok(bearer) = HeaderValue::from_str(&format!("Bearer {}", self.settings.token)) else {
            return false;
        };
        request.headers_mut().insert("Authorization", bearer);
        let Ok((mut socket, _)) = connect(request) else {
            return false;
        };
        limit_waiting(&mut socket);
        self.set(Status::Online);
        let mut last_seen = Instant::now();
        while self.alive() {
            match socket.read() {
                Ok(Message::Text(text)) => {
                    last_seen = Instant::now();
                    if let Some(answer) = self.answer(text.as_str()) {
                        if socket.send(Message::text(answer)).is_err() {
                            break;
                        }
                    }
                }
                Ok(Message::Close(_)) => break,
                Ok(_) => last_seen = Instant::now(),
                Err(Error::Io(error)) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if last_seen.elapsed() > SILENCE {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = socket.close(None);
        true
    }

    fn answer(&self, text: &str) -> Option<String> {
        let request: Value = serde_json::from_str(text).ok()?;
        let id = request["id"].as_u64()?;
        let outcome = {
            let mut scene = self.scene.lock().unwrap_or_else(|error| error.into_inner());
            mcp::call(&mut scene, request["name"].as_str().unwrap_or(""), &request["arguments"])
        };
        self.ctx.request_repaint();
        Some(match outcome {
            Ok(blocks) => json!({ "id": id, "content": blocks, "isError": false }).to_string(),
            Err(text) => json!({ "id": id, "text": text, "isError": true }).to_string(),
        })
    }
}

fn limit_waiting(socket: &mut WebSocket<MaybeTlsStream<TcpStream>>) {
    let timeout = Some(POLL);
    let _ = match socket.get_mut() {
        MaybeTlsStream::Plain(stream) => stream.set_read_timeout(timeout),
        MaybeTlsStream::Rustls(stream) => stream.get_ref().set_read_timeout(timeout),
        _ => Ok(()),
    };
}
