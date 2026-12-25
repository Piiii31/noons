//! The program of a chat stays open between messages, and may start while one is still being
//! written: starting it takes longer than many an answer. One waits at most, for the chat in front.

use std::any::Any;
use std::future::Future;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::json;
use tokio::process::Child;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use crate::chat::{control, permission_mode, read, write, ChatMode, ChatRequest, Line, Running};
use crate::claude::Session;
use crate::engine::ClaudeCli;

/// How long one waits for the next message.
const WAITS: Duration = Duration::from_secs(10 * 60);
/// How long it has to end by itself, with what it left running.
const GRACE: Duration = Duration::from_millis(1500);
/// How long it may take to say that it did what it was told: it may just be starting.
const AGREES: Duration = Duration::from_secs(10);

/// A program that can wait for the next message.
pub trait Waits: Send + 'static {
    /// Returns when it does something nobody asked it for, or has ended.
    fn speaks(&mut self) -> impl Future<Output = ()> + Send;
    /// Closes its input, at which it ends.
    fn closes(&mut self) -> &mut Child;
}

/// The program that waits for the next message, if there is one. Cloning shares it.
#[derive(Clone, Default)]
pub struct Held(Arc<Mutex<Option<Waiting>>>);

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Held")
    }
}

struct Waiting {
    fixed: u64,
    session: String,
    /// Asks for it. Dropped, it ends.
    back: oneshot::Sender<oneshot::Sender<Box<dyn Any + Send>>>,
    /// Is over once it is gone.
    waits: JoinHandle<()>,
}

/// Where the program of a turn waits for the next.
#[derive(Debug, Clone)]
pub struct Stays {
    pub held: Held,
    /// Folders made for it, which must be there for as long as it is.
    pub needs: Vec<Arc<tempfile::TempDir>>,
}

impl Held {
    fn lock(&self) -> MutexGuard<'_, Option<Waiting>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends the one that waits, and returns once it is gone.
    pub async fn end(&self) {
        let waits = self.lock().take().map(|one| one.waits);
        if let Some(waits) = waits {
            let _ = waits.await;
        }
    }

    /// Whether one waits for this conversation that was started with all this. `fixed` stands for
    /// what only a start can tell it.
    pub fn waits(&self, fixed: u64, session: &str) -> bool {
        let here =
            |one: &Waiting| one.fixed == fixed && one.session == session && !one.back.is_closed();
        self.lock().as_ref().is_some_and(here)
    }

    /// The one that waits. Nothing when it was started for something else, and then it ends.
    pub async fn take<P: Waits>(&self, fixed: u64, session: &str) -> Option<P> {
        let waiting = self.lock().take()?;
        if waiting.fixed != fixed || waiting.session != session {
            return None;
        }
        let (to, comes) = oneshot::channel();
        waiting.back.send(to).ok()?;
        comes.await.ok()?.downcast().ok().map(|program| *program)
    }

    /// Lets it wait here, in place of the one that did.
    pub fn keep<P: Waits>(&self, mut program: P, fixed: u64, session: &str) {
        let (back, mut wanted) = oneshot::channel::<oneshot::Sender<Box<dyn Any + Send>>>();
        let waits = tokio::spawn(async move {
            let to = tokio::select! {
                biased;
                to = &mut wanted => to.ok(),
                () = program.speaks() => None,
                () = sleep(WAITS) => None,
            };
            // Else whoever asks now would wait for the end of this one.
            drop(wanted);
            match to {
                Some(to) => drop(to.send(Box::new(program))),
                None => {
                    let child = program.closes();
                    if timeout(GRACE, child.wait()).await.is_err() {
                        let _ = child.kill().await;
                    }
                }
            }
        });
        let session = session.to_string();
        *self.lock() = Some(Waiting {
            fixed,
            session,
            back,
            waits,
        });
    }
}

impl Waits for Running {
    async fn speaks(&mut self) {
        while let Ok(Some(line)) = self.lines.next_segment().await {
            if !read(&line).is_empty() {
                return;
            }
        }
    }

    fn closes(&mut self) -> &mut Child {
        self.stdin = None;
        &mut self.child
    }
}

impl Running {
    /// Tells one that waited what this message changes. False when it does not do it, or is gone.
    pub(crate) async fn agrees(&mut self, req: &ChatRequest) -> bool {
        // Also when it is the same: leaving a plan changes it without a word.
        let mode = json!({ "subtype": "set_permission_mode", "mode": permission_mode(req.mode) });
        let mut tells = vec![mode];
        if self.model != req.model {
            tells.push(json!({ "subtype": "set_model", "model": req.model }));
            self.model = req.model.clone();
        }
        let mut left = tells.len();
        for (n, tell) in tells.into_iter().enumerate() {
            write(&mut self.stdin, &control(&format!("noon-{n}"), tell)).await;
        }
        let answers = async {
            while left > 0 {
                let Ok(Some(line)) = self.lines.next_segment().await else {
                    return false;
                };
                for item in read(&line) {
                    match item {
                        Line::Response { outcome: Ok(_), .. } => left -= 1,
                        _ => return false,
                    }
                }
            }
            true
        };
        timeout(AGREES, answers).await.unwrap_or(false)
    }
}

impl ClaudeCli {
    /// What this message needs that only a start can tell a Claude, as one number.
    pub(crate) fn fixed(&self, req: &ChatRequest) -> u64 {
        let mut all = DefaultHasher::new();
        // Made anew for each message, so it is what they hold that counts.
        if let Some(dir) = &req.plugin_dir {
            holds(dir, dir, &mut all);
        }
        let tools = req.toolbox.as_ref().map(|tools| tools.tools());
        let rest = ChatRequest {
            message: String::new(),
            // To go back to its own model it has to start again.
            model: req.model.as_ref().map(|_| String::new()),
            mode: ChatMode::default(),
            session: Session::None,
            plugin_dir: None,
            spent: 0.0,
            toolbox: None,
            stays: None,
            ..req.clone()
        };
        format!("{:?} {tools:?} {rest:?}", self.program).hash(&mut all);
        all.finish()
    }
}

/// Every file in a folder, by name and by what is in it.
fn holds(top: &Path, dir: &Path, all: &mut DefaultHasher) {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut paths: Vec<_> = entries.map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        path.strip_prefix(top).unwrap_or(&path).hash(all);
        match path.is_dir() {
            true => holds(top, &path, all),
            false => std::fs::read(&path).unwrap_or_default().hash(all),
        }
    }
}

pub(crate) fn id_of(session: &Session) -> &str {
    match session {
        Session::New(id) | Session::Resume(id) => id,
        Session::None => "",
    }
}
