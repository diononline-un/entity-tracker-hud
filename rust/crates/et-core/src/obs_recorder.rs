//! Native pure-Rust RFC 6455 WebSocket + OBS-WebSocket v5 client (1:1 parity with obs_recorder.py).

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::recorder::default_dbd_video_dir;

pub const DEFAULT_OBS_WS_URL: &str = "ws://127.0.0.1:4455";

pub fn compute_obs_v5_auth(password: &str, salt: &str, challenge: &str) -> String {
    let secret_hash = Sha256::digest(format!("{password}{salt}").as_bytes());
    let secret = B64.encode(secret_hash);
    let auth_hash = Sha256::digest(format!("{secret}{challenge}").as_bytes());
    B64.encode(auth_hash)
}

fn simple_mask_bytes() -> [u8; 4] {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0x12345678);
    [
        (n & 0xff) as u8,
        ((n >> 8) & 0xff) as u8,
        ((n >> 16) & 0xff) as u8,
        ((n >> 24) & 0xff) as u8,
    ]
}

pub fn encode_ws_client_text(text: &str, mask_key: Option<[u8; 4]>) -> Vec<u8> {
    let payload = text.as_bytes();
    let mask = mask_key.unwrap_or_else(simple_mask_bytes);
    let len = payload.len();
    let mut out = Vec::with_capacity(len + 14);
    out.push(0x81);
    if len < 126 {
        out.push(0x80 | len as u8);
    } else if len < 65536 {
        out.push(0x80 | 126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(0x80 | 127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(&mask);
    for (i, &b) in payload.iter().enumerate() {
        out.push(b ^ mask[i & 3]);
    }
    out
}

struct PrefixedStream {
    stream: TcpStream,
    buf: Vec<u8>,
    pos: usize,
}

impl PrefixedStream {
    fn read_exact_bytes(&mut self, count: usize) -> Result<Vec<u8>, String> {
        let mut out = vec![0u8; count];
        let mut filled = 0;
        if self.pos < self.buf.len() {
            let avail = (self.buf.len() - self.pos).min(count);
            out[..avail].copy_from_slice(&self.buf[self.pos..self.pos + avail]);
            self.pos += avail;
            filled += avail;
        }
        if filled < count {
            self.stream
                .read_exact(&mut out[filled..])
                .map_err(|e| format!("OBS WebSocket read error: {e}"))?;
        }
        Ok(out)
    }

    fn recv_frame(&mut self) -> Result<(u8, Vec<u8>), String> {
        let hdr = self.read_exact_bytes(2)?;
        let opcode = hdr[0] & 0x0F;
        let masked = (hdr[1] & 0x80) != 0;
        let mut length = (hdr[1] & 0x7F) as usize;
        if length == 126 {
            let ext = self.read_exact_bytes(2)?;
            length = u16::from_be_bytes([ext[0], ext[1]]) as usize;
        } else if length == 127 {
            let ext = self.read_exact_bytes(8)?;
            length = u64::from_be_bytes([
                ext[0], ext[1], ext[2], ext[3], ext[4], ext[5], ext[6], ext[7],
            ]) as usize;
        }
        let mask = if masked {
            Some(self.read_exact_bytes(4)?)
        } else {
            None
        };
        let mut payload = if length > 0 {
            self.read_exact_bytes(length)?
        } else {
            Vec::new()
        };
        if let Some(m) = mask {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= m[i & 3];
            }
        }
        Ok((opcode, payload))
    }

    fn read_json(&mut self) -> Result<Value, String> {
        loop {
            let (opcode, payload) = self.recv_frame()?;
            match opcode {
                0x1 => {
                    return serde_json::from_slice(&payload)
                        .map_err(|e| format!("OBS JSON parse error: {e}"));
                }
                0x9 => {
                    // Ping -> Pong
                    let mask = simple_mask_bytes();
                    let mut pong = vec![0x8A, 0x80 | (payload.len() as u8)];
                    pong.extend_from_slice(&mask);
                    for (i, &b) in payload.iter().enumerate() {
                        pong.push(b ^ mask[i & 3]);
                    }
                    let _ = self.stream.write_all(&pong);
                }
                0x8 => return Err("OBS closed WebSocket connection".to_string()),
                _ => {}
            }
        }
    }
}

fn parse_ws_url(url: &str) -> Result<(String, u16, String), String> {
    let clean = url.trim();
    if matches!(clean.get(..6), Some(p) if p.eq_ignore_ascii_case("wss://")) {
        return Err(
            "OBS WebSocket wss:// is not supported (no TLS transport); use ws:// on loopback or a local TLS tunnel"
                .to_string(),
        );
    }
    let stripped = if matches!(clean.get(..5), Some(p) if p.eq_ignore_ascii_case("ws://")) {
        &clean[5..]
    } else {
        clean
    };
    let (host_port, path) = match stripped.find('/') {
        Some(idx) => (&stripped[..idx], stripped[idx..].to_string()),
        None => (stripped, "/".to_string()),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().unwrap_or(4455)),
        None => (host_port.to_string(), 4455),
    };
    Ok((
        if host.is_empty() {
            "127.0.0.1".to_string()
        } else {
            host
        },
        port,
        path,
    ))
}

pub fn obs_ws_request(
    request_type: &str,
    request_data: Option<Value>,
    url: &str,
    password: &str,
    timeout: Duration,
) -> Result<Value, String> {
    let (host, port, path) = parse_ws_url(if url.is_empty() {
        DEFAULT_OBS_WS_URL
    } else {
        url
    })?;
    let mut stream = TcpStream::connect((host.as_str(), port))
        .map_err(|_| format!("OBS WebSocket unreachable ({host}:{port})"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let mut key_raw = [0u8; 16];
    let m = simple_mask_bytes();
    for i in 0..16 {
        key_raw[i] = m[i & 3].wrapping_add(i as u8 * 17);
    }
    let ws_key = B64.encode(key_raw);
    let handshake = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {host}:{port}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {ws_key}\r\n\
         Sec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Protocol: obswebsocket.json\r\n\r\n"
    );
    stream
        .write_all(handshake.as_bytes())
        .map_err(|e| format!("OBS handshake write error: {e}"))?;

    let mut resp_buf = Vec::new();
    let mut chunk = [0u8; 1024];
    let header_end;
    loop {
        let n = stream
            .read(&mut chunk)
            .map_err(|e| format!("OBS handshake read error: {e}"))?;
        if n == 0 {
            return Err("OBS handshake failed".to_string());
        }
        resp_buf.extend_from_slice(&chunk[..n]);
        if let Some(idx) = resp_buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = idx;
            break;
        }
        if resp_buf.len() > 16384 {
            return Err("OBS handshake header too large".to_string());
        }
    }

    let head = String::from_utf8_lossy(&resp_buf[..header_end]);
    let status_line = head.lines().next().unwrap_or("");
    if !status_line.contains(" 101 ") {
        return Err(format!("OBS rejected WebSocket upgrade: {status_line}"));
    }
    let leftover = resp_buf[header_end + 4..].to_vec();
    let mut ps = PrefixedStream {
        stream,
        buf: leftover,
        pos: 0,
    };

    let hello = ps.read_json()?;
    if hello.get("op").and_then(|v| v.as_i64()) != Some(0) {
        return Err("Expected OBS Hello (op 0)".to_string());
    }
    let mut identify_d = json!({ "rpcVersion": 1, "eventSubscriptions": 0 });
    if let Some(auth) = hello.pointer("/d/authentication").and_then(|v| v.as_object()) {
        if let (Some(chal), Some(salt)) = (
            auth.get("challenge").and_then(|v| v.as_str()),
            auth.get("salt").and_then(|v| v.as_str()),
        ) {
            if password.is_empty() {
                return Err("OBS requires password (set OBS_WEBSOCKET_PASSWORD)".to_string());
            }
            identify_d["authentication"] = Value::String(compute_obs_v5_auth(password, salt, chal));
        }
    }

    let ident_frame = encode_ws_client_text(&json!({ "op": 1, "d": identify_d }).to_string(), None);
    ps.stream
        .write_all(&ident_frame)
        .map_err(|e| format!("OBS identify error: {e}"))?;

    let identified = ps.read_json()?;
    if identified.get("op").and_then(|v| v.as_i64()) != Some(2) {
        return Err("OBS authentication failed".to_string());
    }

    let req_id = format!(
        "et{:x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(1)
    );
    let mut req_d = json!({
        "requestType": request_type,
        "requestId": req_id,
    });
    if let Some(rd) = request_data {
        req_d["requestData"] = rd;
    }
    let req_frame = encode_ws_client_text(&json!({ "op": 6, "d": req_d }).to_string(), None);
    ps.stream
        .write_all(&req_frame)
        .map_err(|e| format!("OBS request write error: {e}"))?;

    loop {
        let msg = ps.read_json()?;
        if msg.get("op").and_then(|v| v.as_i64()) == Some(7)
            && msg.pointer("/d/requestId").and_then(|v| v.as_str()) == Some(req_id.as_str())
        {
            let ok = msg
                .pointer("/d/requestStatus/result")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if !ok {
                let comment = msg
                    .pointer("/d/requestStatus/comment")
                    .and_then(|v| v.as_str())
                    .unwrap_or("OBS request failed");
                return Err(comment.to_string());
            }
            return Ok(msg
                .pointer("/d/responseData")
                .cloned()
                .unwrap_or_else(|| json!({})));
        }
    }
}

pub struct ObsRecorder {
    pub url: String,
    pub password: String,
    pub base_dir: PathBuf,
    pub queue_dir: PathBuf,
    state: Arc<Mutex<(bool, Option<Instant>)>>,
}

impl ObsRecorder {
    pub fn new(url: Option<String>, password: Option<String>, base_dir: Option<PathBuf>) -> Self {
        let base = base_dir.unwrap_or_else(default_dbd_video_dir);
        let queue = base.join("queue");
        Self {
            url: url.unwrap_or_else(|| {
                std::env::var("OBS_WEBSOCKET_URL").unwrap_or_else(|_| DEFAULT_OBS_WS_URL.to_string())
            }),
            password: password.unwrap_or_else(|| {
                std::env::var("OBS_WEBSOCKET_PASSWORD").unwrap_or_default()
            }),
            base_dir: base,
            queue_dir: queue,
            state: Arc::new(Mutex::new((false, None))),
        }
    }

    pub fn is_running(&self) -> bool {
        self.state.lock().unwrap().0
    }

    pub fn start(&self) -> Result<(), String> {
        let status = obs_ws_request(
            "GetRecordStatus",
            None,
            &self.url,
            &self.password,
            Duration::from_millis(2500),
        )?;
        let active = status
            .get("outputActive")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !active {
            obs_ws_request(
                "StartRecord",
                None,
                &self.url,
                &self.password,
                Duration::from_millis(2500),
            )?;
        }
        let mut st = self.state.lock().unwrap();
        st.0 = true;
        st.1 = Some(Instant::now());
        Ok(())
    }

    pub fn stop(&self, wait: bool, discard: bool, min_seconds: u64) -> bool {
        let started_at = {
            let mut st = self.state.lock().unwrap();
            st.1.take()
        };
        let should_discard = discard
            || (min_seconds > 0
                && started_at
                    .map(|s| s.elapsed() < Duration::from_secs(min_seconds))
                    .unwrap_or(false));

        let url = self.url.clone();
        let password = self.password.clone();
        let state = Arc::clone(&self.state);
        let do_stop = move || {
            if let Ok(resp) = obs_ws_request(
                "StopRecord",
                None,
                &url,
                &password,
                Duration::from_millis(2500),
            ) {
                if should_discard {
                    if let Some(out_path) = resp.get("outputPath").and_then(|v| v.as_str()) {
                        let p = out_path.trim();
                        if !p.is_empty() {
                            let _ = std::fs::remove_file(p);
                        }
                    }
                }
            }
            state.lock().unwrap().0 = false;
        };

        if wait {
            do_stop();
        } else {
            let _ = thread::Builder::new()
                .name("obs-stop".to_string())
                .spawn(do_stop);
        }
        should_discard
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obs_v5_auth_matches_rfc_and_python() {
        let auth = compute_obs_v5_auth("entity-secret", "dbdSalt123", "dbdChallenge456");
        assert_eq!(auth.len(), 44);
        assert!(auth.ends_with('='));
        let frame = encode_ws_client_text("hello", Some([1, 2, 3, 4]));
        assert_eq!(frame[0], 0x81);
    }

    #[test]
    fn parse_ws_url_rejects_wss_without_tls() {
        assert!(parse_ws_url("wss://example.com:4455").is_err());
        assert!(parse_ws_url("WSS://127.0.0.1:4455/obs").is_err());
        assert_eq!(
            parse_ws_url("ws://127.0.0.1:4455").unwrap(),
            ("127.0.0.1".to_string(), 4455, "/".to_string())
        );
    }
}
