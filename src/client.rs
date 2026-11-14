use serde_json::{json, Value};
use std::env;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static REQ_COUNTER: AtomicU64 = AtomicU64::new(1);

pub struct HerdrClient {
    socket_path: String,
}

impl HerdrClient {
    pub fn from_env() -> Result<Self, String> {
        let socket_path = env::var("HERDR_SOCKET_PATH")
            .ok()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "HERDR_SOCKET_PATH is not set".to_string())?;
        Ok(Self { socket_path })
    }

    pub fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = format!(
            "tilish_{}_{}",
            std::process::id(),
            REQ_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let req = json!({
            "id": id,
            "method": method,
            "params": params,
        });
        let mut line = serde_json::to_string(&req).map_err(|e| format!("encode request: {e}"))?;
        line.push('\n');

        let mut stream = UnixStream::connect(&self.socket_path)
            .map_err(|e| format!("connect {}: {e}", self.socket_path))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .map_err(|e| format!("set read timeout: {e}"))?;
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .map_err(|e| format!("set write timeout: {e}"))?;
        stream
            .write_all(line.as_bytes())
            .map_err(|e| format!("write request: {e}"))?;

        let mut reader = BufReader::new(stream);
        let mut resp_line = String::new();
        reader
            .read_line(&mut resp_line)
            .map_err(|e| format!("read response: {e}"))?;

        let resp: Value =
            serde_json::from_str(&resp_line).map_err(|e| format!("decode response: {e}"))?;
        if resp.get("ok").and_then(Value::as_bool) == Some(false) || resp.get("error").is_some() {
            return Err(format!("Herdr API {method} failed: {}", resp["error"]));
        }
        Ok(resp.get("result").cloned().unwrap_or(resp))
    }
}
