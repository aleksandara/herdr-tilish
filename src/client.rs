use serde_json::{json, Value};
use std::env;
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static REQ_COUNTER: AtomicU64 = AtomicU64::new(1);

#[cfg(unix)]
fn connect_and_exchange(socket_path: &str, line: &str) -> Result<String, String> {
    let mut stream =
        UnixStream::connect(socket_path).map_err(|e| format!("connect {socket_path}: {e}"))?;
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
    let bytes = reader
        .read_line(&mut resp_line)
        .map_err(|e| format!("read response: {e}"))?;
    if bytes == 0 {
        return Err("read response: unexpected EOF from Herdr socket".to_string());
    }
    Ok(resp_line)
}

#[cfg(windows)]
fn connect_and_exchange(socket_path: &str, line: &str) -> Result<String, String> {
    use std::fs::OpenOptions;
    use std::thread;
    use std::time::Instant;

    const ERROR_PIPE_BUSY: i32 = 231;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut pipe = loop {
        match OpenOptions::new().read(true).write(true).open(socket_path) {
            Ok(f) => break f,
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(format!("connect {socket_path}: {e}")),
        }
    };
    pipe.write_all(line.as_bytes())
        .map_err(|e| format!("write request: {e}"))?;
    pipe.flush().map_err(|e| format!("flush request: {e}"))?;

    let mut reader = BufReader::new(pipe);
    let mut resp_line = String::new();
    let bytes = reader
        .read_line(&mut resp_line)
        .map_err(|e| format!("read response: {e}"))?;
    if bytes == 0 {
        return Err("read response: unexpected EOF from Herdr pipe".to_string());
    }
    Ok(resp_line)
}

pub struct HerdrClient {
    socket_path: String,
}

impl HerdrClient {
    pub fn new(socket_path: impl Into<String>) -> Self {
        Self {
            socket_path: socket_path.into(),
        }
    }

    pub fn from_env() -> Result<Self, String> {
        let socket_path = env::var("HERDR_SOCKET_PATH")
            .ok()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "HERDR_SOCKET_PATH is not set".to_string())?;
        Ok(Self::new(socket_path))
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

        let resp_line = connect_and_exchange(&self.socket_path, &line)?;

        let resp: Value =
            serde_json::from_str(&resp_line).map_err(|e| format!("decode response: {e}"))?;
        if resp.get("ok").and_then(Value::as_bool) == Some(false)
            || resp.get("error").is_some_and(|e| !e.is_null())
        {
            return Err(format!("Herdr API {method} failed: {}", resp["error"]));
        }
        Ok(resp.get("result").cloned().unwrap_or(resp))
    }
}
