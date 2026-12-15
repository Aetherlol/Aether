use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env,
    net::SocketAddr,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    net::TcpListener,
    sync::{mpsc, oneshot},
    time::{interval, timeout},
};

const ANSWER_TIMEOUT: Duration = Duration::from_secs(20);
const HEARTBEAT: Duration = Duration::from_secs(25);
const MAX_ROOMS: usize = 500;

type Shared = Arc<Relay>;
type Room = (u64, mpsc::Sender<String>);

struct Relay {
    rooms: Mutex<HashMap<String, Room>>,
    waiting: Mutex<HashMap<u64, (String, oneshot::Sender<Value>)>>,
    counter: AtomicU64,
}

fn valid(token: &str) -> bool {
    (24..=128).contains(&token.len()) && token.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .filter(|token| valid(token))
        .map(str::to_string)
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

#[tokio::main]
async fn main() {
    let port = env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(10000);
    let relay = Arc::new(Relay {
        rooms: Mutex::new(HashMap::new()),
        waiting: Mutex::new(HashMap::new()),
        counter: AtomicU64::new(1),
    });
    let app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/mcp", post(mcp_with_header))
        .route("/mcp/{token}", post(mcp_with_path))
        .route("/phone", get(phone))
        .with_state(relay);
    let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port)))
        .await
        .expect("could not bind the port");
    axum::serve(listener, app).await.expect("server stopped");
}

async fn mcp_with_header(State(relay): State<Shared>, headers: HeaderMap, Json(message): Json<Value>) -> Response {
    let Some(token) = bearer(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    handle(relay, token, message).await
}

async fn mcp_with_path(State(relay): State<Shared>, Path(token): Path<String>, Json(message): Json<Value>) -> Response {
    if !valid(&token) {
        return StatusCode::NOT_FOUND.into_response();
    }
    handle(relay, token, message).await
}

async fn handle(relay: Shared, token: String, message: Value) -> Response {
    let Some(id) = message.get("id").cloned() else {
        return StatusCode::ACCEPTED.into_response();
    };
    let params = &message["params"];
    let result = match message["method"].as_str() {
        Some("initialize") => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-11-25"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "Aether", "version": "0.2.0" }
        }),
        Some("ping") => json!({}),
        Some("tools/list") => tools(),
        Some("tools/call") => forward(&relay, &token, params).await,
        _ => {
            return Json(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } }))
                .into_response();
        }
    };
    Json(json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response()
}

fn failure(text: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": true })
}

async fn forward(relay: &Relay, token: &str, params: &Value) -> Value {
    let sender = locked(&relay.rooms).get(token).map(|(_, sender)| sender.clone());
    let Some(sender) = sender else {
        return failure("The Aether app is not connected. Open Aether on the phone and turn AI on.");
    };
    let id = relay.counter.fetch_add(1, Ordering::Relaxed);
    let (reply, answer) = oneshot::channel();
    locked(&relay.waiting).insert(id, (token.to_string(), reply));
    let request = json!({ "id": id, "name": params["name"], "arguments": params["arguments"] }).to_string();
    if sender.send(request).await.is_err() {
        locked(&relay.waiting).remove(&id);
        return failure("The Aether app disconnected.");
    }
    match timeout(ANSWER_TIMEOUT, answer).await {
        Ok(Ok(result)) => result,
        _ => {
            locked(&relay.waiting).remove(&id);
            failure("The Aether app did not answer in time.")
        }
    }
}

async fn phone(State(relay): State<Shared>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
    let Some(token) = bearer(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let full = {
        let rooms = locked(&relay.rooms);
        rooms.len() >= MAX_ROOMS && !rooms.contains_key(&token)
    };
    if full {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    upgrade.on_upgrade(move |socket| connection(relay, token, socket))
}

async fn connection(relay: Shared, token: String, mut socket: WebSocket) {
    let session = relay.counter.fetch_add(1, Ordering::Relaxed);
    let (outgoing, mut queue) = mpsc::channel::<String>(16);
    locked(&relay.rooms).insert(token.clone(), (session, outgoing));
    let mut heartbeat = interval(HEARTBEAT);
    loop {
        tokio::select! {
            queued = queue.recv() => match queued {
                Some(text) => {
                    if socket.send(Message::text(text)).await.is_err() {
                        break;
                    }
                }
                None => break,
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Text(text))) => deliver(&relay, &token, text.as_str()),
                Some(Ok(_)) => {}
                _ => break,
            },
            _ = heartbeat.tick() => {
                if socket.send(Message::Ping(Bytes::new())).await.is_err() {
                    break;
                }
            }
        }
    }
    let mut rooms = locked(&relay.rooms);
    if rooms.get(&token).is_some_and(|(current, _)| *current == session) {
        rooms.remove(&token);
    }
}

fn deliver(relay: &Relay, token: &str, text: &str) {
    let Ok(answer) = serde_json::from_str::<Value>(text) else {
        return;
    };
    let Some(id) = answer["id"].as_u64() else {
        return;
    };
    let reply = {
        let mut waiting = locked(&relay.waiting);
        if !waiting.get(&id).is_some_and(|(owner, _)| owner == token) {
            return;
        }
        waiting.remove(&id).map(|(_, reply)| reply)
    };
    let Some(reply) = reply else {
        return;
    };
    let result = json!({
        "content": [{ "type": "text", "text": answer["text"].as_str().unwrap_or("") }],
        "isError": answer["isError"].as_bool().unwrap_or(false)
    });
    let _ = reply.send(result);
}

fn tools() -> Value {
    let id = json!({ "type": "integer" });
    let vector = json!({ "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 });
    let shapes = json!(["cube", "sphere", "cylinder", "cone", "plane", "torus"]);
    let tool = |name: &str, about: &str, fields: Value, required: &[&str]| {
        json!({ "name": name, "description": about,
            "inputSchema": { "type": "object", "properties": fields, "required": required } })
    };
    json!({ "tools": [
        tool("list_objects", "List every object in the scene", json!({}), &[]),
        tool("add_object", "Add a shape at the origin", json!({ "shape": { "type": "string", "enum": shapes } }), &["shape"]),
        tool("update_object", "Change an object. Y is up, rotation is in degrees, color is RGB 0-255",
            json!({ "id": id, "position": vector, "rotation": vector, "scale": vector, "color": vector, "visible": { "type": "boolean" } }), &["id"]),
        tool("duplicate_object", "Copy an object", json!({ "id": id }), &["id"]),
        tool("delete_object", "Delete an object", json!({ "id": id }), &["id"]),
        tool("undo", "Undo the last change", json!({}), &[])
    ] })
}
