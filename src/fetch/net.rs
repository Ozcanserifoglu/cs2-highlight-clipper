//! HTTP behind a small trait, so tests can serve canned replies.

use std::io::Read;
use std::time::Duration;

use anyhow::Result;

pub type Body = Box<dyn Read + Send>;

pub trait Http: Send + Sync {
    /// GET `url`. Any status comes back as `Ok`; only network errors fail.
    fn get(&self, url: &str) -> Result<(u16, Body)>;

    /// GET `url`, with the length of the body when the server says it.
    fn get_sized(&self, url: &str) -> Result<(u16, Option<u64>, Body)> {
        let (status, body) = self.get(url)?;
        Ok((status, None, body))
    }

    /// POST a form to `url`. Any status comes back as `Ok`.
    fn post_form(&self, url: &str, form: &[(String, String)]) -> Result<(u16, Body)> {
        let _ = (url, form);
        anyhow::bail!("this client cannot post")
    }

    /// Send `body` as JSON, or nothing, with `token` to say who asks. Any
    /// status comes back as `Ok`.
    fn send_json(
        &self,
        method: &str,
        url: &str,
        token: Option<&str>,
        body: Option<&str>,
    ) -> Result<(u16, Body)> {
        let _ = (method, url, token, body);
        anyhow::bail!("this client cannot send JSON")
    }
}

/// The real client.
pub struct UreqHttp {
    agent: ureq::Agent,
}

impl Default for UreqHttp {
    fn default() -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .user_agent(concat!("cs2clip/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        UreqHttp { agent }
    }
}

impl Http for UreqHttp {
    fn get(&self, url: &str) -> Result<(u16, Body)> {
        let resp = self.agent.get(url).call()?;
        let status = resp.status().as_u16();
        Ok((status, Box::new(resp.into_body().into_reader())))
    }

    fn get_sized(&self, url: &str) -> Result<(u16, Option<u64>, Body)> {
        let resp = self.agent.get(url).call()?;
        let status = resp.status().as_u16();
        let len = resp.body().content_length();
        Ok((status, len, Box::new(resp.into_body().into_reader())))
    }

    fn post_form(&self, url: &str, form: &[(String, String)]) -> Result<(u16, Body)> {
        let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let resp = self.agent.post(url).send_form(pairs)?;
        let status = resp.status().as_u16();
        Ok((status, Box::new(resp.into_body().into_reader())))
    }

    fn send_json(
        &self,
        method: &str,
        url: &str,
        token: Option<&str>,
        body: Option<&str>,
    ) -> Result<(u16, Body)> {
        let mut req = ureq::http::Request::builder().method(method).uri(url);
        if let Some(token) = token {
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        let resp = match body {
            Some(b) => {
                let req = req.header("Content-Type", "application/json").body(b)?;
                self.agent.run(req)?
            }
            None => self.agent.run(req.body(())?)?,
        };
        let status = resp.status().as_u16();
        Ok((status, Box::new(resp.into_body().into_reader())))
    }
}

/// Read a short reply body as text (at most 64 KiB).
pub fn read_text(body: Body) -> String {
    let mut s = String::new();
    let _ = body.take(64 * 1024).read_to_string(&mut s);
    s
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};

    use super::*;

    /// Answers one request with 401 and gives back what was sent.
    fn serve() -> (String, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1/x", listener.local_addr().unwrap());
        let seen = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let (mut text, mut len) = (String::new(), 0);
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let line = line.trim_end().to_ascii_lowercase();
                if let Some(n) = line.strip_prefix("content-length: ") {
                    len = n.parse().unwrap();
                }
                if line.is_empty() {
                    break;
                }
                text += &format!("{line}\n");
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            s.write_all(b"HTTP/1.1 401 No\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}")
                .unwrap();
            text + &String::from_utf8(body).unwrap()
        });
        (url, seen)
    }

    #[test]
    fn json_requests_carry_the_token_and_body() {
        for (method, token, body) in [
            ("PUT", Some("abc"), Some(r#"{"a":1}"#)),
            ("DELETE", Some("abc"), None),
            ("POST", None, Some("{}")),
        ] {
            let (url, seen) = serve();
            let http = UreqHttp::default();
            let (status, answer) = http.send_json(method, &url, token, body).unwrap();
            assert_eq!((status, read_text(answer).as_str()), (401, "{}"));
            let seen = seen.join().unwrap();
            assert!(seen.starts_with(&format!("{} /v1/x ", method.to_ascii_lowercase())));
            assert_eq!(
                seen.contains("authorization: bearer abc\n"),
                token.is_some()
            );
            assert_eq!(
                seen.contains("content-type: application/json"),
                body.is_some()
            );
            assert!(seen.ends_with(body.unwrap_or("\n")), "{seen}");
        }
    }
}
