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
}

/// Read a short reply body as text (at most 64 KiB).
pub fn read_text(body: Body) -> String {
    let mut s = String::new();
    let _ = body.take(64 * 1024).read_to_string(&mut s);
    s
}
