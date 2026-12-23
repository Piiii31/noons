//! The browser and app tools of the steps of a run. The flow file says that its steps may browse,
//! or in which apps they may work, and the person allowed that when they started it. So a step asks
//! only about an address that nobody wrote and no page or search showed, about each site it clicks
//! and types on, and about what sends, buys, deletes or the like. With nobody there to ask, the
//! answer is no.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use flow_core::{refs, render, to_markdown, Flow, NodeKind, Ref};
use flow_runner::{
    Approver, Checkpoint, Right, RunOptions, StepOf, StepTools, ToolAnswer, ToolSpec, Toolbox,
};
use serde_json::{json, Value};

use super::{desktop, Reach, DOES, OPEN_RIGHT};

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
    options.own = Some(step_tools(Arc::new(reach), flow, &options, run, ask));
    options
}

/// The same with what is given, for tests.
pub fn step_tools(
    reach: Arc<Reach>,
    flow: &Flow,
    options: &RunOptions,
    run: &str,
    ask: Option<Approver>,
) -> StepTools {
    reach.begins(run, &written(flow, options), &options.workdir);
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
                last: Mutex::default(),
            })
        }),
    }
}

/// What people wrote of a run: the flow itself, and its prompts with the inputs filled in. What
/// steps answered is not in it, since a page can put words into an answer.
fn written(flow: &Flow, options: &RunOptions) -> String {
    let mut inputs = options.inputs.clone();
    for (name, spec) in &flow.meta.inputs {
        if let Some(default) = &spec.default {
            inputs.entry(name.clone()).or_insert(default.clone());
        }
    }
    let mut text = to_markdown(flow).unwrap_or_default();
    for value in inputs.values() {
        text.push('\n');
        text.push_str(value);
    }
    // An address holds the words of an input as a%20b, or as a+b.
    let coded = |space: &str| {
        let of = |(name, value): (&String, &String)| {
            let value = skill_hub::encode(value.trim(), "");
            (name.clone(), value.replace("%20", space))
        };
        inputs.iter().map(of).collect::<BTreeMap<_, _>>()
    };
    let ways = [coded("%20"), coded("+"), inputs.clone()];
    let mut graphs = vec![&flow.graph];
    while let Some(graph) = graphs.pop() {
        for node in &graph.nodes {
            match &node.kind {
                NodeKind::Agent(agent) => {
                    // An answer is a gap here, so an address that holds one stays unknown.
                    let gaps: BTreeMap<String, String> = refs(&agent.prompt)
                        .into_iter()
                        .filter_map(|one| match one {
                            Ref::Output(node) | Ref::Feedback(node) => Some((node, " ".into())),
                            Ref::Input(_) => None,
                        })
                        .collect();
                    for inputs in &ways {
                        if let Ok(prompt) = render(&agent.prompt, inputs, &gaps, &gaps) {
                            text.push('\n');
                            text.push_str(&prompt);
                        }
                    }
                }
                NodeKind::Loop(l) => graphs.push(&l.body),
                NodeKind::Flow(f) => graphs.push(&f.body),
                _ => {}
            }
        }
    }
    text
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
    /// The page this step opened last: steps beside it open pages of their own.
    last: Mutex<Option<String>>,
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
    fn last(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.last.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Asks about what the yes at the start does not cover, and gives all that is allowed then.
    async fn allowed(&self, name: &str, input: &Value) -> Result<Vec<Right>, String> {
        let wanted = || {
            let model = self.model.as_deref();
            let all = self.reach.wants(&self.step, model, name, input);
            let mut missing = all.clone();
            missing.retain(|right| !self.reach.covers(&right.key));
            (all, missing)
        };
        let (all, missing) = wanted();
        if missing.is_empty() {
            return Ok(all);
        }
        let _one = self.asking.lock().await;
        // It may have been allowed while another question was waiting.
        let (all, wants) = wanted();
        if wants.is_empty() {
            return Ok(all);
        }
        let says: Vec<&str> = wants.iter().map(|right| right.says.as_str()).collect();
        let yes = match &self.ask {
            None => false,
            Some(ask) => ask
                .ask(Checkpoint {
                    node: self.step.clone(),
                    message: format!(
                        "The step \"{}\" wants to {}.",
                        self.step,
                        says.join(", and to ")
                    ),
                    input: String::new(),
                    plan: false,
                    reconciliation: false,
                    question: true,
                })
                .await
                .is_some(),
        };
        let page = !DOES.contains(&name) && wants.iter().any(|r| r.key.starts_with(OPEN_RIGHT));
        match (yes, &self.ask) {
            (true, _) => Ok(all),
            (false, Some(_)) if !page => Err("The person did not allow this, so it was not done.".into()),
            (false, None) if !page => Err("Nobody is there to allow this, so it was not done.".into()),
            (false, Some(_)) => Err("The person did not allow this address. It was not opened. Use one a search or a page showed.".into()),
            (false, None) => Err("Nobody is there to allow an address that no search or page showed, so it was not opened. Use one that was shown.".into()),
        }
    }
}

impl Toolbox for Reaching {
    fn tools(&self) -> Vec<ToolSpec> {
        let mut tools = self.reach.tools();
        tools.retain(|tool| tool.looks || !self.looks);
        tools
    }

    fn call<'a>(
        &'a self,
        name: &'a str,
        mut input: Value,
    ) -> Pin<Box<dyn Future<Output = ToolAnswer> + Send + 'a>> {
        Box::pin(async move {
            if name == "browser_extract" && input["url"].as_str().is_none_or(str::is_empty) {
                let last = self.last().clone();
                let last = last.ok_or("this step has opened no page yet: use browser_navigate")?;
                match input.as_object_mut() {
                    Some(input) => input.insert("url".into(), json!(last)),
                    None => return Err("give what to read as an object".into()),
                };
            }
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
            let answer = call.await;
            if name == "browser_navigate" && answer.is_ok() {
                *self.last() = Some(super::url_of(&input));
            }
            answer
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

    #[test]
    fn an_address_with_the_words_of_an_input_in_it_is_known() {
        let file = "---\nflowagent: 1\nname: find\npermissions: [Browse]\ninputs:\n  words: {type: text}\n---\n\n```flow\nnodes:\n  - id: look\n    type: agent\n    prompt: \"Open https://videos.example/results?q={{inputs.words}} and read it.\"\nedges: []\n```\n";
        let flow = flow_core::parse(file).unwrap();
        let options = RunOptions {
            inputs: [("words".into(), "river stones & moss".into())].into(),
            ..RunOptions::default()
        };
        let known = super::super::addresses(&written(&flow, &options));
        for words in ["river%20stones%20%26%20moss", "river+stones+%26+moss"] {
            let page = format!("https://videos.example/results?q={words}");
            assert!(known.contains(&page), "{page}: {known:?}");
        }
    }
}
