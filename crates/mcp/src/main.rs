//! `ayatsuri2d-mcp`: a Model Context Protocol server on stdio that bridges
//! an AI agent (Claude Code, Claude Desktop, Cursor, any MCP client) to a
//! running Ayatsuri2D. It speaks MCP's JSON-RPC on stdin and stdout, and
//! talks to the editor over the Ayatsuri API (the WebSocket API apps like
//! VTube Studio use), where it registers as "Ayatsuri MCP" and waits for
//! the user to press Allow once. Tools come from the editor's own list
//! (`Ayatsuri.ListTools`), so this binary needs no change when a tool is
//! added there.
//!
//! Usage: `ayatsuri2d-mcp [--port 22033] [--host 127.0.0.1]`. Logs go to
//! stderr; stdout carries MCP messages only.

use std::io::{BufRead, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use tungstenite::stream::MaybeTlsStream;

const PROTOCOL: &str = "2025-06-18";
const NAME: &str = "Ayatsuri MCP";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const INSTRUCTIONS: &str = "Ayatsuri2D is a 2D rigging editor (a Live2D Cubism alternative). \
These tools read and edit the project open in the running editor. Start with get_model, \
then list_parameters, list_parts, list_meshes and list_deformers to learn the rig; \
screenshot shows the model at the current parameter values; set_parameter_values poses it. \
Every edit (keys, deformers, parameters, renames) is one undo step in the editor, so the \
user can undo it. Object arguments take an id or the display name.";

/// How long to wait for the user's Allow click before giving up on a call.
const ALLOW_WAIT: Duration = Duration::from_secs(90);

fn main() {
    let mut port: u16 = 22033;
    let mut host = String::from("127.0.0.1");
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--port" => {
                if let Some(p) = args.next().and_then(|p| p.parse().ok()) {
                    port = p;
                }
            }
            "--host" => {
                if let Some(h) = args.next() {
                    host = h;
                }
            }
            "--help" | "-h" => {
                eprintln!("ayatsuri2d-mcp [--port 22033] [--host 127.0.0.1]");
                return;
            }
            _ => {}
        }
    }
    let mut server = Server { link: Link::new(host, port), initialized: false };
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let _ = writeln!(
                    out,
                    "{}",
                    rpc_error(Value::Null, -32700, &format!("parse error: {e}"))
                );
                let _ = out.flush();
                continue;
            }
        };
        if let Some(reply) = server.dispatch(&req) {
            let _ = writeln!(out, "{reply}");
            let _ = out.flush();
        }
    }
}

fn rpc_error(id: Value, code: i64, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}

fn rpc_result(id: Value, result: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

struct Server {
    link: Link,
    initialized: bool,
}

impl Server {
    /// One JSON-RPC message in; the reply out, or None for a notification.
    fn dispatch(&mut self, req: &Value) -> Option<String> {
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let id = req.get("id").cloned();
        let params = req.get("params").cloned().unwrap_or(Value::Null);
        // notifications have no id and get no reply
        let Some(id) = id else {
            if method == "notifications/initialized" {
                self.initialized = true;
            }
            return None;
        };
        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": PROTOCOL,
                "capabilities": { "tools": { "listChanged": false }, "resources": { "listChanged": false } },
                "serverInfo": { "name": NAME, "title": "Ayatsuri2D", "version": VERSION },
                "instructions": INSTRUCTIONS,
            })),
            "ping" => Ok(json!({})),
            "tools/list" => self.link.list_tools().map(|tools| json!({ "tools": tools })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(Value::Object(Map::new()));
                match self.link.call_tool(name, args) {
                    Ok(v) => Ok(tool_content(v, false)),
                    Err(Fail::Tool(message)) => Ok(tool_content(Value::String(message), true)),
                    Err(Fail::Link(e)) => Err(e),
                }
            }
            "resources/list" => Ok(json!({ "resources": [
                { "uri": "ayatsuri://model", "name": "model", "title": "The open model", "mimeType": "application/json",
                  "description": "What get_model, list_parameters, list_parts, list_meshes and list_deformers return, in one document" },
                { "uri": "ayatsuri://screenshot", "name": "screenshot", "title": "The model as it stands", "mimeType": "image/png" },
                { "uri": "ayatsuri://log", "name": "log", "title": "The editor's log", "mimeType": "text/plain" }
            ] })),
            "resources/read" => {
                let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
                self.read_resource(uri)
            }
            "prompts/list" => Ok(json!({ "prompts": [] })),
            _ => Err(format!("method not found: {method}")),
        };
        Some(match result {
            Ok(v) => rpc_result(id, v),
            Err(message) => {
                let code = if message.starts_with("method not found") { -32601 } else { -32000 };
                rpc_error(id, code, &message)
            }
        })
    }

    fn read_resource(&mut self, uri: &str) -> Result<Value, String> {
        let text = |v: Value| json!({ "contents": [{ "uri": uri, "mimeType": "application/json", "text": v.to_string() }] });
        let call = |link: &mut Link, name: &str, args: Value| -> Result<Value, String> {
            match link.call_tool(name, args) {
                Ok(v) => Ok(v),
                Err(Fail::Tool(m)) | Err(Fail::Link(m)) => Err(m),
            }
        };
        match uri {
            "ayatsuri://model" => {
                let mut doc = Map::new();
                for (key, tool) in [
                    ("model", "get_model"),
                    ("parameters", "list_parameters"),
                    ("parts", "list_parts"),
                    ("meshes", "list_meshes"),
                    ("deformers", "list_deformers"),
                ] {
                    doc.insert(key.into(), call(&mut self.link, tool, json!({}))?);
                }
                Ok(text(Value::Object(doc)))
            }
            "ayatsuri://screenshot" => {
                let v = call(&mut self.link, "screenshot", json!({}))?;
                let data = v.get("image_png").and_then(Value::as_str).unwrap_or("");
                Ok(json!({ "contents": [{ "uri": uri, "mimeType": "image/png", "blob": data }] }))
            }
            "ayatsuri://log" => {
                let v = call(&mut self.link, "get_log", json!({ "lines": 200 }))?;
                let lines: Vec<&str> = v
                    .get("lines")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                Ok(
                    json!({ "contents": [{ "uri": uri, "mimeType": "text/plain", "text": lines.join("\n") }] }),
                )
            }
            _ => Err(format!("unknown resource {uri}")),
        }
    }
}

/// A tool's result as MCP content: an image when the editor sent one,
/// else the JSON as text.
fn tool_content(v: Value, is_error: bool) -> Value {
    if let Some(png) = v.get("image_png").and_then(Value::as_str) {
        let w = v.get("width").cloned().unwrap_or(Value::Null);
        let h = v.get("height").cloned().unwrap_or(Value::Null);
        return json!({
            "content": [
                { "type": "image", "data": png, "mimeType": "image/png" },
                { "type": "text", "text": json!({ "width": w, "height": h }).to_string() }
            ],
            "isError": is_error
        });
    }
    let text = match &v {
        Value::String(s) => s.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    };
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

/// Why a tool call did not return a result: the tool itself refused
/// (shown to the agent as a tool error), or the link to the editor broke.
enum Fail {
    Tool(String),
    Link(String),
}

type Socket = tungstenite::WebSocket<MaybeTlsStream<TcpStream>>;

/// The connection to the editor's API, made on first use and remade when
/// it drops.
struct Link {
    host: String,
    port: u16,
    ws: Option<Socket>,
    token: Option<String>,
    next_id: u64,
}

impl Link {
    fn new(host: String, port: u16) -> Self {
        Self {
            host,
            port,
            ws: None,
            token: token_file()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty()),
            next_id: 1,
        }
    }

    fn list_tools(&mut self) -> Result<Value, String> {
        let r = self.request("Ayatsuri.ListTools", json!({}))?;
        r.get("Tools").cloned().ok_or_else(|| "the editor sent no tool list".to_string())
    }

    fn call_tool(&mut self, name: &str, args: Value) -> Result<Value, Fail> {
        let reply = self
            .raw_request("Ayatsuri.CallTool", json!({ "Name": name, "Arguments": args }))
            .map_err(Fail::Link)?;
        if reply.get("Type").and_then(Value::as_str) == Some("Error") {
            let data = reply.get("Data");
            let kind =
                data.and_then(|d| d.get("ErrorType")).and_then(Value::as_str).unwrap_or("Error");
            let message = data.and_then(|d| d.get("Message")).and_then(Value::as_str).unwrap_or("");
            return Err(Fail::Tool(if message.is_empty() {
                kind.to_string()
            } else {
                message.to_string()
            }));
        }
        reply
            .get("Data")
            .and_then(|d| d.get("Result"))
            .cloned()
            .ok_or_else(|| Fail::Link("the editor sent no result".to_string()))
    }

    /// A request whose reply must be a Response; an Error becomes Err.
    fn request(&mut self, method: &str, data: Value) -> Result<Value, String> {
        let reply = self.raw_request(method, data)?;
        if reply.get("Type").and_then(Value::as_str) == Some("Error") {
            let kind = reply
                .get("Data")
                .and_then(|d| d.get("ErrorType"))
                .and_then(Value::as_str)
                .unwrap_or("Error");
            return Err(format!("{method}: {kind}"));
        }
        Ok(reply.get("Data").cloned().unwrap_or(Value::Null))
    }

    /// Connect and register if needed, then send and wait for the reply
    /// with the matching RequestId (events in between are skipped).
    fn raw_request(&mut self, method: &str, data: Value) -> Result<Value, String> {
        self.ensure_allowed()?;
        match self.exchange(method, data.clone()) {
            Ok(v) => Ok(v),
            Err(e) => {
                // one reconnect: the editor may have been restarted
                eprintln!("ayatsuri2d-mcp: {e}; reconnecting");
                self.ws = None;
                self.ensure_allowed()?;
                self.exchange(method, data)
            }
        }
    }

    fn exchange(&mut self, method: &str, data: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let rid = id.to_string();
        let msg = json!({
            "Version": "1.0.0", "RequestId": rid, "Type": "Request", "Method": method, "Data": data
        })
        .to_string();
        let ws = self.ws.as_mut().ok_or("not connected")?;
        ws.send(msg.into()).map_err(|e| format!("send: {e}"))?;
        let deadline = Instant::now() + Duration::from_secs(130);
        loop {
            if Instant::now() > deadline {
                return Err("the editor did not answer".into());
            }
            match ws.read() {
                Ok(tungstenite::Message::Text(t)) => {
                    let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                    if v.get("RequestId").and_then(Value::as_str) == Some(rid.as_str()) {
                        return Ok(v);
                    }
                }
                Ok(tungstenite::Message::Close(_)) => {
                    return Err("the editor closed the connection".into());
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(format!("read: {e}")),
            }
        }
    }

    /// Connected, registered and allowed by the user; the token is kept
    /// on disk so Allow is asked once.
    fn ensure_allowed(&mut self) -> Result<(), String> {
        if self.ws.is_none() {
            let url = format!("ws://{}:{}", self.host, self.port);
            let (ws, _) = tungstenite::connect(&url).map_err(|e| {
                format!("could not reach Ayatsuri2D at {url} ({e}); is the editor running with API > Ayatsuri API on?")
            })?;
            if let MaybeTlsStream::Plain(s) = ws.get_ref() {
                let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
            }
            self.ws = Some(ws);
            let mut reg = json!({ "Name": NAME, "Path": std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default() });
            if let (Some(t), Some(m)) = (&self.token, reg.as_object_mut()) {
                m.insert("Token".into(), Value::String(t.clone()));
            }
            let r = self.exchange("RegisterPlugin", reg)?;
            let token = r
                .get("Data")
                .and_then(|d| d.get("Token"))
                .and_then(Value::as_str)
                .ok_or("the editor gave no token")?
                .to_string();
            if self.token.as_deref() != Some(token.as_str()) {
                if let Some(p) = token_file() {
                    if let Some(dir) = p.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let _ = std::fs::write(p, &token);
                }
                self.token = Some(token);
            }
            // wait for Allow in the editor
            let start = Instant::now();
            let mut told = false;
            loop {
                let r = self.exchange("GetIsApproval", json!({}))?;
                if r.get("Data").and_then(|d| d.get("Result")).and_then(Value::as_bool)
                    == Some(true)
                {
                    break;
                }
                if !told {
                    eprintln!(
                        "ayatsuri2d-mcp: waiting for Allow in Ayatsuri2D (the prompt names {NAME})"
                    );
                    told = true;
                }
                if start.elapsed() > ALLOW_WAIT {
                    self.ws = None;
                    return Err("Ayatsuri2D has not allowed this connection yet: press Allow in the editor's prompt (or API Window) and try again".into());
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        Ok(())
    }
}

/// Where the registration token lives, so the user allows the bridge once.
fn token_file() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
    }?;
    Some(base.join("ayatsuri2d").join("mcp-token"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_answers_with_the_protocol_and_tools_capability() {
        let mut s = Server {
            link: Link { host: "127.0.0.1".into(), port: 1, ws: None, token: None, next_id: 1 },
            initialized: false,
        };
        let req = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} });
        let reply: Value = serde_json::from_str(&s.dispatch(&req).unwrap()).unwrap();
        assert_eq!(reply["id"], 1);
        assert_eq!(reply["result"]["protocolVersion"], PROTOCOL);
        assert!(reply["result"]["capabilities"]["tools"].is_object());
        // a notification gets no reply and marks the session initialized
        assert!(
            s.dispatch(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
                .is_none()
        );
        assert!(s.initialized);
        let pong: Value = serde_json::from_str(
            &s.dispatch(&json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" })).unwrap(),
        )
        .unwrap();
        assert_eq!(pong["result"], json!({}));
        let nope: Value = serde_json::from_str(
            &s.dispatch(&json!({ "jsonrpc": "2.0", "id": 3, "method": "nope" })).unwrap(),
        )
        .unwrap();
        assert_eq!(nope["error"]["code"], -32601);
    }

    #[test]
    fn a_tool_call_without_the_editor_is_a_link_error_not_a_crash() {
        let mut s = Server {
            link: Link { host: "127.0.0.1".into(), port: 1, ws: None, token: None, next_id: 1 },
            initialized: true,
        };
        let req = json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "get_model", "arguments": {} } });
        let reply: Value = serde_json::from_str(&s.dispatch(&req).unwrap()).unwrap();
        let msg = reply["error"]["message"].as_str().unwrap();
        assert!(msg.contains("could not reach Ayatsuri2D"), "{msg}");
    }

    #[test]
    fn an_image_result_becomes_image_content() {
        let v = json!({ "image_png": "AAAA", "width": 4, "height": 2 });
        let c = tool_content(v, false);
        assert_eq!(c["content"][0]["type"], "image");
        assert_eq!(c["content"][0]["mimeType"], "image/png");
        let t = tool_content(json!({ "a": 1 }), true);
        assert_eq!(t["isError"], true);
        assert!(t["content"][0]["text"].as_str().unwrap().contains("\"a\": 1"));
    }
}
