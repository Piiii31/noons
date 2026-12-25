//! The browser and app tools of the steps of a run. The flow file says that its steps may browse,
//! or in which apps they may work, and the person allowed that when they started it. So a step asks
//! only about what is final: it sends, buys, deletes or the like. With nobody there to ask, the
//! answer is no.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

use flow_core::Flow;
use flow_runner::{
    Approver, Checkpoint, Fill, RunOptions, StepOf, StepTools, Tell, ToolAnswer, ToolSpec, Toolbox,
};
use serde_json::{json, Value};

use super::research::{RESEARCH, SEARCHES};
use super::steps::{filled, read_page, searched, STEPS};
use super::{desktop, Reach, DOES, LISTEN_RIGHT};

/// Between two looks at which line is being done.
const TELLS: std::time::Duration = std::time::Duration::from_millis(200);

/// The sites a flow may open pages of: none in the list means any. `None` for a flow that does
/// not open pages with Noon's browser.
fn sites_of(permissions: &[String]) -> Option<Vec<String>> {
    let mut sites = Vec::new();
    let mut any = false;
    for permission in permissions {
        match permission.strip_prefix("Browse") {
            Some("") => any = true,
            Some(rest) => {
                let Some(site) = rest.strip_prefix('(').and_then(|s| s.strip_suffix(')')) else {
                    continue;
                };
                let site = super::same(site.trim().trim_start_matches("*."));
                sites.push(site.split(['/', '?']).next().unwrap_or("").to_string());
            }
            None => {}
        }
    }
    match (any, sites.is_empty()) {
        (true, _) => Some(Vec::new()),
        (false, false) => Some(sites),
        (false, true) => None,
    }
}

/// The apps a flow may work in: none when it only says `Desktop`. `None` for a flow that does not
/// work in apps.
fn apps_of(permissions: &[String]) -> Option<Vec<String>> {
    let rests = permissions.iter().filter_map(|p| p.strip_prefix("Desktop"));
    let mut found = None;
    for rest in rests.filter(|rest| rest.is_empty() || rest.starts_with('(')) {
        let apps = found.get_or_insert_with(Vec::new);
        let named = rest.strip_prefix('(').and_then(|app| app.strip_suffix(')'));
        apps.extend(named.and_then(|app| desktop::app_of(app).ok()));
    }
    found
}

/// Gives the steps of a flow that lists `Browse` the browser of Noon's own, and those of one that
/// lists `Desktop(app)` the work in apps. `ask` reaches the person. A flow that lists neither is
/// left as it is, and what does not work on this computer is not given.
pub fn with_reach(
    data: &Path,
    flow: &Flow,
    run: &str,
    ask: Option<Approver>,
    mut options: RunOptions,
) -> RunOptions {
    let sites = sites_of(&flow.meta.permissions);
    let apps = apps_of(&flow.meta.permissions);
    if sites.is_none() && apps.is_none() {
        return options;
    }
    let reach = Reach::new(data.into()).only(sites, apps.unwrap_or_default());
    options.own = Some(step_tools(Arc::new(reach), &options, run, ask));
    options
}

/// The same with what is given, for tests.
pub fn step_tools(
    reach: Arc<Reach>,
    options: &RunOptions,
    run: &str,
    ask: Option<Approver>,
) -> StepTools {
    reach.begins(run, &options.workdir);
    StepTools {
        can: reach.can(),
        give: Arc::new(move |step: StepOf| {
            Arc::new(Reaching {
                reach: reach.clone(),
                step: step.id.into(),
                looks: step.looks,
                model: step.model.map(String::from),
                ask: ask.clone(),
                asking: Default::default(),
            })
        }),
    }
}

struct Reaching {
    reach: Arc<Reach>,
    step: String,
    /// It plans, so it changes nothing.
    looks: bool,
    model: Option<String>,
    ask: Option<Approver>,
    /// The window holds one question of a step at a time.
    asking: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for Reaching {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Reaching").field(&self.step).finish()
    }
}

impl Drop for Reaching {
    fn drop(&mut self) {
        self.reach.ends();
    }
}

impl Reaching {
    /// Asks the person about what is final. Says whether they were asked, once it is allowed.
    async fn allowed(&self, name: &str, input: &Value) -> Result<bool, String> {
        let wants = || {
            let mut wants = self.reach.wants(&self.step, name, input);
            // Who started the flow let it work in apps, which goes with that.
            wants.retain(|right| self.ask.is_some() || right.key != LISTEN_RIGHT);
            wants
        };
        if wants().is_empty() {
            return Ok(false);
        }
        let _one = self.asking.lock().await;
        // The page may have changed while another question was waiting.
        let wants = wants();
        if wants.is_empty() {
            return Ok(false);
        }
        let Some(ask) = &self.ask else {
            return Err("Nobody is there to allow this, so it was not done.".into());
        };
        let says: Vec<&str> = wants.iter().map(|right| right.says.as_str()).collect();
        let message = format!(
            "The step \"{}\" wants to {}.",
            self.step,
            says.join(", and to ")
        );
        let yes = ask.ask(Checkpoint {
            node: self.step.clone(),
            message,
            input: String::new(),
            plan: false,
            reconciliation: false,
            question: true,
        });
        match yes.await {
            Some(_) => Ok(true),
            None => Err("The person did not allow this, so it was not done.".into()),
        }
    }
}

impl Reaching {
    /// Calls a tool, and says meanwhile which line it does.
    async fn calls(&self, name: &str, input: Value, tell: Tell<'_>) -> ToolAnswer {
        let mut call = self.call(name, input);
        let mut before = String::new();
        loop {
            match tokio::time::timeout(TELLS, &mut call).await {
                Ok(answer) => return answer,
                Err(_) => {
                    let now = self.reach.went(&self.step).doing;
                    if now != before {
                        tell(&now);
                        before = now;
                    }
                }
            }
        }
    }
}

impl Toolbox for Reaching {
    fn tools(&self) -> Vec<ToolSpec> {
        let mut tools = self.reach.tools();
        tools.retain(|tool| tool.looks || !self.looks);
        tools
    }

    fn job<'a>(
        &'a self,
        lines: &'a [String],
        fill: Fill<'a>,
        tell: Tell<'a>,
    ) -> Pin<Box<dyn Future<Output = ToolAnswer> + Send + 'a>> {
        Box::pin(async move {
            let lines = lines.iter().map(|line| filled(line, fill));
            let lines: Vec<String> = lines.collect::<Result<_, _>>()?;
            let (mut gave, mut said) = (Vec::new(), Vec::new());
            let mut rest = &lines[..];
            while let Some(line) = rest.first() {
                let searches: Vec<String> = rest.iter().map_while(|line| searched(line)).collect();
                let done = if !searches.is_empty() {
                    let searches = &searches[..searches.len().min(SEARCHES)];
                    tell(&searches.join(", "));
                    let input = json!({ "question": searches.join(", "), "searches": searches });
                    gave.push(self.call(RESEARCH, input).await?);
                    searches.len()
                } else if let Some(url) = read_page(line) {
                    tell(line);
                    let input = json!({ "url": url, "whole": true });
                    gave.push(self.call("browser_navigate", input).await?);
                    1
                } else {
                    let other =
                        |line: &&String| searched(line).is_none() && read_page(line).is_none();
                    let steps: Vec<&String> = rest.iter().take_while(other).collect();
                    let input = json!({ "steps": steps, "alone": true });
                    self.reach.forget_went(&self.step);
                    let answer = self.calls(STEPS, input, tell).await;
                    let went = self.reach.went(&self.step);
                    gave.extend(went.gave);
                    let answer = answer?;
                    let done = went.next.unwrap_or(steps.len());
                    if done == 0 {
                        return Err(answer);
                    }
                    said.push(answer);
                    done
                };
                rest = &rest[done..];
            }
            let all = if gave.is_empty() { said } else { gave };
            Ok(all.join("\n\n"))
        })
    }

    fn call<'a>(
        &'a self,
        name: &'a str,
        input: Value,
    ) -> Pin<Box<dyn Future<Output = ToolAnswer> + Send + 'a>> {
        Box::pin(async move {
            if self.looks && DOES.contains(&name) {
                return Err(
                    "this step only plans, so it does nothing in an app or on a page".into(),
                );
            }
            if let Some(why) = self.reach.refuses(&self.step, name, &input) {
                return Err(why);
            }
            let asked = self.allowed(name, &input).await?;
            let model = self.model.as_deref();
            let call = self.reach.call(&self.step, model, name, &input, asked);
            call.await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_are_read_from_the_permissions() {
        let sites = |list: &[&str]| {
            let list: Vec<String> = list.iter().map(|p| p.to_string()).collect();
            sites_of(&list)
        };
        assert_eq!(sites(&["Read", "WebFetch"]), None);
        assert_eq!(sites(&["Browse"]), Some(vec![]));
        assert_eq!(
            sites(&["Browse(www.Example.com)", "Browse(https://a.org/x)"]),
            Some(vec!["example.com".into(), "a.org".into()])
        );
        // The wider one counts.
        assert_eq!(sites(&["Browse(example.com)", "Browse"]), Some(vec![]));
        assert_eq!(sites(&["Browser"]), None);
    }

    #[test]
    fn apps_are_read_from_the_permissions() {
        let apps = |list: &[&str]| {
            let list: Vec<String> = list.iter().map(|p| p.to_string()).collect();
            apps_of(&list)
        };
        assert_eq!(apps(&["Read", "DesktopThing"]), None);
        assert_eq!(apps(&["Desktop"]), Some(vec![]));
        assert_eq!(
            apps(&["Desktop(Notepad.exe)", "Desktop", "Desktop(--mode)"]),
            Some(vec!["notepad".into()])
        );
    }
}
