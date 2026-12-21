//! A small obs-websocket (protocol v5) client: enough to start and stop a
//! recording and learn where OBS saved it.
//!
//! OBS 28 and later ship the server. Turn it on in OBS under
//! Tools > WebSocket Server Settings; the default address is
//! `ws://127.0.0.1:4455`.

use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tungstenite::{Message, WebSocket};

/// The answer obs-websocket expects for a password, given the `salt` and
/// `challenge` from its Hello message.
pub fn auth_string(password: &str, salt: &str, challenge: &str) -> String {
    let secret = B64.encode(Sha256::digest(format!("{password}{salt}").as_bytes()));
    B64.encode(Sha256::digest(format!("{secret}{challenge}").as_bytes()))
}

/// What to tell the user when nothing answers at `host`.
pub fn not_answering(host: &str) -> String {
    format!(
        "OBS is not answering at {host}. Open OBS, then Tools > WebSocket Server \
         Settings, tick Enable WebSocket server and press Apply."
    )
}

pub struct Obs {
    ws: WebSocket<TcpStream>,
    next_id: u64,
}

impl Obs {
    /// Connect and identify. `addr` is `host:port` (no `ws://` needed).
    pub fn connect(addr: &str, password: Option<&str>) -> Result<Obs> {
        let host = addr
            .trim()
            .trim_start_matches("ws://")
            .trim_end_matches('/')
            .to_string();
        let sock = host
            .to_socket_addrs()
            .with_context(|| format!("reading the OBS address {host}"))?
            .next()
            .ok_or_else(|| anyhow!("no address for {host}"))?;
        let stream = TcpStream::connect_timeout(&sock, Duration::from_secs(3))
            .map_err(|_| anyhow!("{}", not_answering(&host)))?;
        stream.set_read_timeout(Some(Duration::from_secs(15)))?;
        let (ws, _) = tungstenite::client(format!("ws://{host}/"), stream)
            .map_err(|e| anyhow!("websocket handshake with OBS failed: {e}"))?;
        let mut obs = Obs { ws, next_id: 1 };
        obs.identify(password)?;
        Ok(obs)
    }

    fn read_json(&mut self) -> Result<Value> {
        loop {
            match self.ws.read().context("reading from OBS")? {
                Message::Text(t) => return Ok(serde_json::from_str(t.as_str())?),
                Message::Binary(b) => return Ok(serde_json::from_slice(&b)?),
                Message::Close(_) => bail!("OBS closed the connection"),
                _ => continue,
            }
        }
    }

    fn send_json(&mut self, v: &Value) -> Result<()> {
        self.ws
            .send(Message::Text(v.to_string().into()))
            .context("writing to OBS")
    }

    fn identify(&mut self, password: Option<&str>) -> Result<()> {
        let hello = self.read_json()?;
        if hello["op"] != 0 {
            bail!("OBS did not say hello: {hello}");
        }
        let mut d = json!({ "rpcVersion": 1, "eventSubscriptions": 0 });
        if let Some(auth) = hello["d"].get("authentication") {
            let Some(pw) = password.filter(|p| !p.is_empty()) else {
                bail!(
                    "OBS asks for a password. Copy it from Tools > WebSocket Server Settings \
                     > Show Connect Info and pass it with --obs-password"
                );
            };
            let salt = auth["salt"].as_str().unwrap_or_default();
            let challenge = auth["challenge"].as_str().unwrap_or_default();
            d["authentication"] = json!(auth_string(pw, salt, challenge));
        }
        self.send_json(&json!({ "op": 1, "d": d }))?;
        let reply = self.read_json().map_err(|e| {
            anyhow!("OBS closed the connection while signing in, so the password is probably wrong ({e})")
        })?;
        if reply["op"] != 2 {
            bail!("OBS refused the sign in: {reply}");
        }
        Ok(())
    }

    /// Send one request and wait for its answer. Returns `responseData`.
    pub fn request(&mut self, kind: &str, data: Value) -> Result<Value> {
        let id = self.next_id.to_string();
        self.next_id += 1;
        self.send_json(&json!({
            "op": 6,
            "d": { "requestType": kind, "requestId": id, "requestData": data }
        }))?;
        loop {
            let msg = self.read_json()?;
            if msg["op"] != 7 || msg["d"]["requestId"] != id.as_str() {
                continue;
            }
            let status = &msg["d"]["requestStatus"];
            if status["result"] != true {
                bail!(
                    "OBS said no to {kind}: {} (code {})",
                    status["comment"].as_str().unwrap_or("no reason given"),
                    status["code"]
                );
            }
            return Ok(msg["d"].get("responseData").cloned().unwrap_or(Value::Null));
        }
    }

    pub fn start_record(&mut self) -> Result<()> {
        self.request("StartRecord", json!({})).map(|_| ())
    }

    /// Stop and return the file OBS wrote.
    pub fn stop_record(&mut self) -> Result<PathBuf> {
        let r = self.request("StopRecord", json!({}))?;
        r["outputPath"]
            .as_str()
            .map(PathBuf::from)
            .ok_or_else(|| anyhow!("OBS stopped recording but did not say where the file is"))
    }

    pub fn version(&mut self) -> Result<String> {
        let r = self.request("GetVersion", json!({}))?;
        Ok(r["obsVersion"].as_str().unwrap_or("?").to_string())
    }
}

/// A fake obs-websocket server for tests. It answers StartRecord and
/// StopRecord, writes a small file for each recording, and records what it was
/// asked.
#[cfg(test)]
pub mod fake {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;

    pub struct FakeObs {
        pub addr: String,
        pub log: Arc<Mutex<Vec<String>>>,
        pub handle: JoinHandle<()>,
    }

    /// `password`: what the client must prove it knows. `out_dir`: where the
    /// fake recordings go.
    pub fn start(password: Option<&'static str>, out_dir: PathBuf) -> FakeObs {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let log = Arc::new(Mutex::new(Vec::new()));
        let log2 = log.clone();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let mut hello =
                json!({ "op": 0, "d": { "obsWebSocketVersion": "5.5.0", "rpcVersion": 1 } });
            if password.is_some() {
                hello["d"]["authentication"] = json!({ "salt": "pepper", "challenge": "riddle" });
            }
            ws.send(Message::Text(hello.to_string().into())).unwrap();
            let mut count = 0;
            loop {
                let Ok(msg) = ws.read() else { return };
                let Message::Text(t) = msg else { continue };
                let v: Value = serde_json::from_str(t.as_str()).unwrap();
                match v["op"].as_u64() {
                    Some(1) => {
                        if let Some(pw) = password {
                            let want = auth_string(pw, "pepper", "riddle");
                            if v["d"]["authentication"] != want.as_str() {
                                log2.lock().unwrap().push("bad password".into());
                                let _ = ws.close(None);
                                return;
                            }
                        }
                        ws.send(Message::Text(
                            json!({"op": 2, "d": {"negotiatedRpcVersion": 1}})
                                .to_string()
                                .into(),
                        ))
                        .unwrap();
                    }
                    Some(6) => {
                        let kind = v["d"]["requestType"].as_str().unwrap().to_string();
                        log2.lock().unwrap().push(kind.clone());
                        // An event the client did not ask for, to check it is skipped.
                        ws.send(Message::Text(
                            json!({"op": 5, "d": {"eventType": "Noise"}})
                                .to_string()
                                .into(),
                        ))
                        .unwrap();
                        let mut data = json!({});
                        if kind == "StopRecord" {
                            count += 1;
                            let p = out_dir.join(format!("obs_raw_{count}.mkv"));
                            std::fs::write(&p, b"fake video").unwrap();
                            data = json!({ "outputPath": p.to_string_lossy() });
                        }
                        if kind == "GetVersion" {
                            data = json!({ "obsVersion": "31.0.0" });
                        }
                        let reply = json!({ "op": 7, "d": {
                            "requestType": kind, "requestId": v["d"]["requestId"],
                            "requestStatus": { "result": true, "code": 100 },
                            "responseData": data
                        }});
                        ws.send(Message::Text(reply.to_string().into())).unwrap();
                    }
                    _ => {}
                }
            }
        });
        FakeObs { addr, log, handle }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_matches_the_protocol_example() {
        // Worked example from the obs-websocket protocol document.
        assert_eq!(
            auth_string(
                "supersecretpassword",
                "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
                "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY="
            ),
            "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4="
        );
    }

    #[test]
    fn start_stop_with_password() {
        let dir = tempfile::tempdir().unwrap();
        let fake = fake::start(Some("hunter2"), dir.path().to_path_buf());
        let mut obs = Obs::connect(&fake.addr, Some("hunter2")).unwrap();
        assert_eq!(obs.version().unwrap(), "31.0.0");
        obs.start_record().unwrap();
        let file = obs.stop_record().unwrap();
        assert!(file.ends_with("obs_raw_1.mkv"));
        assert_eq!(
            *fake.log.lock().unwrap(),
            ["GetVersion", "StartRecord", "StopRecord"]
        );
    }

    #[test]
    fn closed_port_gets_a_plain_hint() {
        // Bind and drop a listener to find a port nobody listens on.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let err = Obs::connect(&format!("127.0.0.1:{port}"), None)
            .err()
            .unwrap();
        let text = format!("{err:#}");
        assert!(text.starts_with("OBS is not answering"), "{text}");
        assert!(!text.contains("os error"), "{text}");
    }

    #[test]
    fn missing_password_is_explained() {
        let dir = tempfile::tempdir().unwrap();
        let fake = fake::start(Some("hunter2"), dir.path().to_path_buf());
        let err = Obs::connect(&fake.addr, None).err().unwrap().to_string();
        assert!(err.contains("--obs-password"), "{err}");
    }

    #[test]
    fn wrong_password_fails() {
        let dir = tempfile::tempdir().unwrap();
        let fake = fake::start(Some("hunter2"), dir.path().to_path_buf());
        assert!(Obs::connect(&fake.addr, Some("nope")).is_err());
        fake.handle.join().unwrap();
        assert_eq!(*fake.log.lock().unwrap(), ["bad password"]);
    }
}
