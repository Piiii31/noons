//! How the hub reads the web: over HTTPS, with answers cached on disk.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::HubError;

/// The most one answer may be.
const MAX_BODY: u64 = 25 * 1024 * 1024;
const API: &str = "https://api.github.com/";

pub trait Fetch: Send + Sync {
    /// The body of a successful GET. A cached copy may be up to `max_age` old.
    fn get(
        &self,
        url: &str,
        max_age: Duration,
    ) -> impl Future<Output = Result<Vec<u8>, HubError>> + Send;
}

/// GitHub over HTTPS.
pub struct Web {
    agent: ureq::Agent,
    token: Option<String>,
}

impl Web {
    pub fn new(token: Option<String>) -> Self {
        let config = ureq::Agent::config_builder()
            .https_only(true)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent("flowagent")
            .build();
        Web {
            agent: config.into(),
            token: token.filter(|t| !t.is_empty()),
        }
    }
}

impl Web {
    /// One request, with the token or without it.
    async fn ask(&self, url: &str, token: Option<&str>) -> Result<Vec<u8>, (u16, HubError)> {
        let mut request = self.agent.get(url);
        // The token goes to GitHub's API and nowhere else.
        if url.starts_with(API) {
            request = request
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28");
            if let Some(token) = token {
                request = request.header("Authorization", format!("Bearer {token}"));
            }
        }
        let url = url.to_string();
        let answer = tokio::task::spawn_blocking(move || {
            let mut response = request
                .call()
                .map_err(|e| (0, HubError::Http(e.to_string())))?;
            let status = response.status().as_u16();
            let header = |name: &str| {
                response
                    .headers()
                    .get(name)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
            };
            if !(200..300).contains(&status) {
                let remaining = header("x-ratelimit-remaining");
                let why = refusal(status, remaining, header("x-ratelimit-reset"), &url);
                return Err((status, why));
            }
            response
                .body_mut()
                .with_config()
                .limit(MAX_BODY)
                .read_to_vec()
                .map_err(|e| (status, HubError::Http(e.to_string())))
        });
        answer
            .await
            .map_err(|e| (0, HubError::Http(e.to_string())))?
    }
}

impl Fetch for Web {
    async fn get(&self, url: &str, _max_age: Duration) -> Result<Vec<u8>, HubError> {
        let token = self.token.as_deref().filter(|_| url.starts_with(API));
        match self.ask(url, token).await {
            // A token GitHub no longer has would stop every search: what is public needs
            // none, so it is asked again without.
            Err((status, _)) if unwanted(status, token.is_some()) => self.ask(url, None).await,
            answer => answer,
        }
        .map_err(|(_, why)| why)
    }
}

/// Whether the refusal is of the token itself, which was sent.
fn unwanted(status: u16, sent: bool) -> bool {
    sent && status == 401
}

/// What a failed status means for the person running the command.
fn refusal(status: u16, remaining: Option<u64>, reset: Option<u64>, url: &str) -> HubError {
    match status {
        403 | 429 if remaining == Some(0) || status == 429 => {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            HubError::RateLimited(reset.map_or(60, |r| r.saturating_sub(now) + 1))
        }
        404 | 422 => HubError::NotFound(url.to_string()),
        _ => HubError::Http(format!("status {status} from {url}")),
    }
}

/// Keeps answers in a folder, so that GitHub's request limits last longer.
pub struct Cached<F> {
    inner: F,
    dir: PathBuf,
}

impl<F> Cached<F> {
    pub fn new(inner: F, dir: PathBuf) -> Self {
        Cached { inner, dir }
    }

    pub fn inner(&self) -> &F {
        &self.inner
    }

    fn file(&self, url: &str) -> PathBuf {
        let mut hasher = DefaultHasher::new();
        url.hash(&mut hasher);
        self.dir.join(format!("{:016x}", hasher.finish()))
    }

    /// The first line of a cache file is the address it answers.
    fn read(&self, url: &str, max_age: Duration) -> Option<Vec<u8>> {
        let file = self.file(url);
        let age = fs::metadata(&file).ok()?.modified().ok()?.elapsed().ok()?;
        if age >= max_age {
            return None;
        }
        let stored = fs::read(file).ok()?;
        let body = stored.strip_prefix(url.as_bytes())?.strip_prefix(b"\n")?;
        Some(body.to_vec())
    }

    fn write(&self, url: &str, body: &[u8]) {
        // A cache that cannot be written only means asking GitHub again.
        let _ = fs::create_dir_all(&self.dir);
        let mut stored = format!("{url}\n").into_bytes();
        stored.extend_from_slice(body);
        let _ = fs::write(self.file(url), stored);
    }
}

impl<F: Fetch> Fetch for Cached<F> {
    async fn get(&self, url: &str, max_age: Duration) -> Result<Vec<u8>, HubError> {
        if let Some(body) = self.read(url, max_age) {
            return Ok(body);
        }
        let body = self.inner.get(url, max_age).await?;
        // Nothing asks for an answer of age zero again, such as a skill's files.
        if !max_age.is_zero() {
            self.write(url, &body);
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_token_that_was_sent_and_refused_is_given_up() {
        assert!(unwanted(401, true));
        assert!(!unwanted(401, false));
        assert!(!unwanted(403, true));
        assert!(!unwanted(404, true));
    }

    #[test]
    fn refusals_say_what_to_do() {
        let limited = refusal(403, Some(0), Some(0), "u");
        assert!(!limited.to_string().contains("token"), "{limited}");
        assert!(matches!(
            refusal(429, None, None, "u"),
            HubError::RateLimited(_)
        ));
        assert!(matches!(
            refusal(404, Some(10), None, "u"),
            HubError::NotFound(_)
        ));
        assert!(matches!(
            refusal(403, Some(10), None, "u"),
            HubError::Http(_)
        ));
    }
}
