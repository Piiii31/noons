//! The few tools a chat has in hand, and two that reach all the others. A model finds the right
//! one of ten sooner than of forty, and carries less with each thing it thinks. What stands
//! behind comes with its guide, when a job needs it.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use flow_runner::{DoneBefore, Right, ToolAnswer, ToolSpec, Toolbox};
use serde_json::{json, Value};

use crate::builtin::{planning_guide, FLOW_FORMAT};
use crate::chat::ChatMessage;
use crate::create::{model_menu, ProviderNote};
use crate::fitting::{fitting, Kind, Thing};

const MORE: &str = "noon_more";
const USE: &str = "noon_use";

const HANDBOOK: &str = include_str!("../builtin/handbook.md");
/// The tools in front that a chat may have to do without.
const MAY_LACK: [&str; 5] = [
    "research",
    "do_steps",
    "browser_navigate",
    "desktop_observe",
    "desktop_show",
];

/// How many installed skills are told of with what each is for, and how many more by name. A
/// guide stays short enough that Codex, which cuts an answer at 10,000 tokens, passes on all.
const SKILLS_DESCRIBED: usize = 12;
const SKILLS_NAMED: usize = 25;
const CONNECTORS_NAMED: usize = 10;
const FLOWS_NAMED: usize = 10;
/// Of one provider.
const MODELS_NAMED: usize = 5;
/// How much is said of one.
const ABOUT: usize = 100;

/// What stands behind: each part with what it is for and its tools. A tool that is in no part
/// stands in front.
const PARTS: [(&str, &str, &[&str]); 6] = [
    (
        "flows",
        "write, change, start, follow or stop them, and which model for a step",
        &[
            "read_flow",
            "write_flow",
            "start_flow",
            "wait_flow",
            "wait_any",
            "flow_status",
            "stop_flow",
            "find_work",
            "list_models",
        ],
    ),
    (
        "repeats",
        "a flow at set times, after another flow, or for each new file in a folder",
        &["schedule_flow", "add_trigger", "read_flow", "write_flow"],
    ),
    (
        "missions",
        "a big job of many pieces that are built side by side and checked",
        &[
            "propose_mission",
            "continue_mission",
            "set_piece",
            "start_piece",
            "mission_status",
            "note_mission",
            "wait_any",
            "find_work",
        ],
    ),
    (
        "add",
        "find and install a skill or a program, connect a service such as Gmail",
        &[
            "read_skill",
            "find_skills",
            "find_programs",
            "research_council",
            "add_skill",
            "add_program",
        ],
    ),
    (
        "sites",
        "sign in to a site, a picture of a page, which apps are open, a note on how they want \
         things done in an app",
        &[
            "browser_request_login",
            "browser_screenshot",
            "browser_close",
            "desktop_list_windows",
            "desktop_note",
        ],
    ),
    (
        "code",
        "what a change in the code of this folder touches",
        &["project_search"],
    ),
];

/// Gives the guide of a part, by the part's name.
pub(crate) type Guide = Arc<dyn Fn(&str) -> String + Send + Sync>;

/// The tools of a chat with few of them in front, and what `message` knows of what the person
/// has, for the guides that come with the others.
pub fn in_front(all: Arc<dyn Toolbox>, message: &ChatMessage) -> Arc<dyn Toolbox> {
    let known = message.clone();
    front(all, Arc::new(move |part| guide(part, &known)))
}

/// What every model is told at the start of a chat, without the lines about tools and parts that
/// are not here, such as those of a browser that is still being downloaded.
pub fn handbook(given: &[ToolSpec]) -> String {
    let more = given.iter().find(|tool| tool.name == MORE);
    let parts = more.map_or(&Value::Null, |more| &more.properties["part"]["enum"]);
    let has = |name: &str| given.iter().any(|tool| tool.name == name);
    let is_there = |line: &&str| {
        let mut named = line.split('`').skip(1).step_by(2);
        let lacks = named.any(|name| MAY_LACK.contains(&name) && !has(name));
        let part = PARTS
            .iter()
            .find(|(name, ..)| line.starts_with(&format!("- {name}: ")));
        let is_part = |(name, ..): &(&str, &str, &[&str])| {
            let mut there = parts.as_array().into_iter().flatten();
            there.any(|part| part == name)
        };
        !lacks && part.is_none_or(is_part)
    };
    let lines: Vec<&str> = HANDBOOK.trim().lines().filter(is_there).collect();
    lines.join("\n")
}

/// The guide of a part, with what the person has for it.
fn guide(part: &str, message: &ChatMessage) -> String {
    let of = |kind| best_first(&message.has, kind, &message.text);
    let said = match part {
        "flows" => vec![
            Some(include_str!("../builtin/flows.md").into()),
            Some(planning_guide()),
            saved_list(&of(Kind::Flow)),
            Some(step_skills(&of(Kind::Skill))),
            connector_list(&of(Kind::Connector), &of(Kind::ToSetUp)),
            (!message.providers.is_empty()).then(|| some_models(&message.providers)),
            Some(FLOW_FORMAT.into()),
        ],
        "add" => vec![
            Some(include_str!("../builtin/add.md").into()),
            connector_list(&of(Kind::Connector), &of(Kind::ToSetUp)),
        ],
        "repeats" => vec![Some(include_str!("../builtin/repeats.md").into())],
        "missions" => vec![Some(include_str!("../builtin/missions.md").into())],
        "sites" => vec![Some(include_str!("../builtin/sites.md").into())],
        _ => Vec::new(),
    };
    let said: Vec<String> = said.into_iter().flatten().collect();
    said.join("\n\n---\n\n")
}

/// What the person has of a kind, what fits their words first.
fn best_first<'a>(has: &'a [Thing], kind: Kind, asked: &str) -> Vec<&'a Thing> {
    let found: Vec<&Thing> = fitting(has, asked)
        .into_iter()
        .map(|fit| fit.thing)
        .collect();
    let mut all: Vec<&Thing> = has.iter().filter(|one| one.kind == kind).collect();
    all.sort_by_key(|one| {
        found
            .iter()
            .position(|best| best == one)
            .unwrap_or(usize::MAX)
    });
    all
}

/// The first `most` of them, one on a line with what it is for.
fn lines(things: &[&Thing], most: usize) -> String {
    let shown = things.iter().take(most);
    shown
        .map(|one| {
            let about: String = one.about.chars().take(ABOUT).collect();
            format!("\n- {}: {about}", one.name)
        })
        .collect()
}

/// The names of those after the first `after`, up to `most`.
fn names(things: &[&Thing], after: usize, most: usize) -> String {
    let named = things.iter().skip(after).take(most);
    named
        .map(|one| one.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The saved flows, so that even a model that does not look knows what is there.
fn saved_list(flows: &[&Thing]) -> Option<String> {
    (!flows.is_empty()).then(|| {
        format!(
            "Saved flows. Run one, call it from your flow, or change it (read_flow, then \
             write_flow with overwrite: true):{}",
            lines(flows, FLOWS_NAMED)
        )
    })
}

/// The connectors a step may name, and those that have to be set up first.
fn connector_list(ready: &[&Thing], other: &[&Thing]) -> Option<String> {
    let mut said = Vec::new();
    if !ready.is_empty() {
        said.push(format!(
            "Connectors set up on this computer. A step uses one with `mcp: [name]`, and Noon \
             fills in its settings when you save the flow:{}",
            lines(ready, CONNECTORS_NAMED)
        ));
    }
    if !other.is_empty() {
        said.push(format!(
            "Claude Code also has these, not set up for flows yet; ask for one with \
             <connectors-needed> before you use it: {}.",
            names(other, 0, CONNECTORS_NAMED)
        ));
    }
    (!said.is_empty()).then(|| said.join("\n\n"))
}

/// The skills a step may be given.
fn step_skills(skills: &[&Thing]) -> String {
    if skills.is_empty() {
        return "No skills are installed, so add none.".into();
    }
    let mut text = format!(
        "Installed skills a step may use. Put one on a step it fits, with `skills: [name]`:{}",
        lines(skills, SKILLS_DESCRIBED)
    );
    let more = names(skills, SKILLS_DESCRIBED, SKILLS_NAMED);
    if !more.is_empty() {
        text.push_str(&format!("\nAlso installed: {more}."));
    }
    text
}

/// The models a step may be put on, the first few of each provider.
fn some_models(providers: &[ProviderNote]) -> String {
    let mut few = providers.to_vec();
    for note in &mut few {
        note.models.truncate(MODELS_NAMED);
    }
    let more = match few == providers {
        true => "",
        false => "\nThere are more: `list_models` shows them, the best first for a job.",
    };
    model_menu(&few) + more
}

/// `all`, with only what most jobs need in front.
pub(crate) fn front(all: Arc<dyn Toolbox>, guide: Guide) -> Arc<dyn Toolbox> {
    Arc::new(Front { all, guide })
}

struct Front {
    all: Arc<dyn Toolbox>,
    guide: Guide,
}

impl fmt::Debug for Front {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Front of {:?}", self.all)
    }
}

/// The name of a tool of Noon's, however it is called: Claude Code puts the server before it.
pub(crate) fn plain(tool: &str) -> &str {
    tool.strip_prefix("mcp__noon__").unwrap_or(tool)
}

/// Whether the call only reads one of Noon's own guides.
pub(crate) fn reads_guide(tool: &str) -> bool {
    plain(tool) == MORE
}

/// What a call through `noon_use` stands for: the tool it names and what that is given.
/// `None` for every other call.
pub(crate) fn meant(tool: &str, input: &Value) -> Option<(String, Value)> {
    let name = plain(tool);
    let before = &tool[..tool.len() - name.len()];
    let (name, input) = (name == USE).then(|| inside(input))??;
    Some((format!("{before}{name}"), input))
}

/// The tool a call through `noon_use` names, and what that is given. Small models give the
/// second as text, or leave the wrapping out.
fn inside(input: &Value) -> Option<(String, Value)> {
    let name = plain(input["tool"].as_str()?.trim());
    let given = match &input["input"] {
        Value::String(text) => serde_json::from_str(text).unwrap_or_default(),
        Value::Null => {
            let mut beside = input.as_object()?.clone();
            beside.retain(|key, _| !matches!(key.as_str(), "tool" | "input"));
            Value::Object(beside)
        }
        given => given.clone(),
    };
    Some((name.into(), given))
}

type Part = (&'static str, &'static str, Vec<ToolSpec>);

impl Front {
    /// The parts of which something is here, each with its tools.
    fn parts(&self) -> Vec<Part> {
        let all = self.all.tools();
        let of = |names: &[&str]| -> Vec<ToolSpec> {
            let named = |name: &&str| all.iter().find(|tool| tool.name == **name).cloned();
            names.iter().filter_map(named).collect()
        };
        PARTS
            .iter()
            .map(|(name, about, names)| (*name, *about, of(names)))
            .filter(|(.., tools)| !tools.is_empty())
            .collect()
    }

    /// The tools of a part and how to reach them, then its guide: read the other way round, a
    /// small model takes the tools for missing ones.
    fn more(&self, name: &str) -> ToolAnswer {
        let parts = self.parts();
        let Some((_, _, tools)) = parts.iter().find(|(part, ..)| *part == name) else {
            let names: Vec<_> = parts.iter().map(|(part, ..)| *part).collect();
            let names = names.join(", ");
            return Err(format!("there is no part {name}. The parts are: {names}"));
        };
        let told: String = tools
            .iter()
            .map(|tool| {
                let (name, about, input) = (&tool.name, &tool.description, &tool.properties);
                let needed = tool.required.join(", ");
                format!("- {name}: {about}\n  input: {input}; needed: {needed}\n")
            })
            .collect();
        let first = &tools[0].name;
        let guide = (self.guide)(name);
        Ok(format!(
            "These tools are not in your own list. Do each through {USE}, for example {USE} with \
             {{\"tool\": \"{first}\", \"input\": {{...}}}}:\n{told}\n---\n\n{guide}"
        ))
    }
}

impl Toolbox for Front {
    fn tools(&self) -> Vec<ToolSpec> {
        let parts = self.parts();
        let behind = |tool: &ToolSpec| parts.iter().any(|(.., tools)| tools.contains(tool));
        let mut tools = self.all.tools();
        tools.retain(|tool| !behind(tool));
        let names: Vec<_> = parts.iter().map(|(name, ..)| *name).collect();
        let about: Vec<_> = parts
            .iter()
            .map(|(name, about, _)| format!("{name} ({about})"))
            .collect();
        tools.push(ToolSpec {
            name: MORE.into(),
            description: format!(
                "Gives the guide and the tools of one part of Noon. Call it before you do any of \
                 this: {}. Then do what it names with {USE}.",
                about.join(", ")
            ),
            properties: json!({ "part": { "type": "string", "enum": names } }),
            required: vec!["part".into()],
            looks: true,
        });
        tools.push(ToolSpec {
            name: USE.into(),
            description: format!(
                "Does one of Noon's tools that are not in your own list, such as one that {MORE} \
                 or an answer named."
            ),
            properties: json!({
                "tool": { "type": "string", "description": "The tool's name" },
                "input": { "type": "object", "description": "What that tool takes" },
            }),
            required: vec!["tool".into(), "input".into()],
            looks: false,
        });
        tools
    }

    fn looks(&self, name: &str) -> Option<bool> {
        match name {
            MORE => Some(true),
            USE => Some(false),
            _ => self.all.looks(name),
        }
    }

    fn begins(&self, chat: &str) {
        self.all.begins(chat);
    }

    fn ends(&self) {
        self.all.ends();
    }

    fn wants(&self, name: &str, input: &Value) -> Vec<Right> {
        match meant(name, input) {
            Some((name, input)) => self.all.wants(&name, &input),
            None => self.all.wants(name, input),
        }
    }

    fn refuses(&self, name: &str, input: &Value) -> Option<String> {
        match meant(name, input) {
            Some((name, input)) => self.all.refuses(&name, &input),
            None => self.all.refuses(name, input),
        }
    }

    fn allow(&self, rights: &[Right]) {
        self.all.allow(rights);
    }

    fn changes_nothing(&self, name: &str, input: &Value) -> bool {
        match meant(name, input) {
            Some((name, input)) => self.all.changes_nothing(&name, &input),
            None => self.all.changes_nothing(name, input),
        }
    }

    fn save_plan(&self, markdown: &str) -> Option<ToolAnswer> {
        self.all.save_plan(markdown)
    }

    fn standing(&self) -> Option<String> {
        self.all.standing()
    }

    fn done_before(&self, asked: &str, front: Option<&str>) -> Option<DoneBefore> {
        self.all.done_before(asked, front)
    }

    fn remember(&self, asked: &str, here: bool) {
        self.all.remember(asked, here);
    }

    fn forget_job(&self, asked: &str) {
        self.all.forget_job(asked);
    }

    fn call<'a>(
        &'a self,
        name: &'a str,
        input: Value,
    ) -> Pin<Box<dyn Future<Output = ToolAnswer> + Send + 'a>> {
        Box::pin(async move {
            let (name, input) = match name {
                USE => inside(&input).ok_or(format!(
                    "`tool` is needed: a tool's name, as {MORE} gives it"
                ))?,
                _ => (name.to_string(), input),
            };
            match name.as_str() {
                MORE => self.more(input["part"].as_str().unwrap_or_default()),
                _ if self.all.looks(&name).is_none() => Err(format!(
                    "there is no tool {name}. {MORE} gives those there are"
                )),
                _ => self.all.call(&name, input).await,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Tools that only note what they are asked.
    #[derive(Debug, Default)]
    struct Pretend(Mutex<Vec<String>>);

    impl Pretend {
        fn note(&self, what: &str, name: &str, input: &Value) {
            self.0
                .lock()
                .unwrap()
                .push(format!("{what} {name} {input}"));
        }
    }

    impl Toolbox for Pretend {
        fn tools(&self) -> Vec<ToolSpec> {
            let one = |name: &str, looks| ToolSpec {
                name: name.into(),
                description: format!("What {name} is for."),
                properties: json!({ "name": { "type": "string", "description": "The flow" } }),
                required: vec!["name".into()],
                looks,
            };
            vec![
                one("list_flows", true),
                one("write_flow", false),
                one("stop_flow", true),
                one("schedule_flow", false),
                one("brand_new", true),
            ]
        }

        fn begins(&self, chat: &str) {
            self.note("begins", chat, &Value::Null);
        }

        fn ends(&self) {
            self.note("ends", "", &Value::Null);
        }

        fn allow(&self, rights: &[Right]) {
            self.note("allow", &rights[0].key, &Value::Null);
        }

        fn wants(&self, name: &str, input: &Value) -> Vec<Right> {
            self.note("wants", name, input);
            vec![Right {
                key: name.into(),
                says: "do it".into(),
            }]
        }

        fn refuses(&self, name: &str, input: &Value) -> Option<String> {
            self.note("refuses", name, input);
            Some("no".into())
        }

        fn changes_nothing(&self, name: &str, input: &Value) -> bool {
            self.note("changes_nothing", name, input);
            true
        }

        fn save_plan(&self, markdown: &str) -> Option<ToolAnswer> {
            self.note("save_plan", markdown, &Value::Null);
            Some(Ok("saved".into()))
        }

        fn standing(&self) -> Option<String> {
            Some("one is running".into())
        }

        fn call<'a>(
            &'a self,
            name: &'a str,
            input: Value,
        ) -> Pin<Box<dyn Future<Output = ToolAnswer> + Send + 'a>> {
            self.note("call", name, &input);
            Box::pin(async { Ok("done".into()) })
        }
    }

    fn in_front() -> (Arc<Pretend>, Arc<dyn Toolbox>) {
        let all = Arc::new(Pretend::default());
        let guide: Guide = Arc::new(|part: &str| format!("How {part} is done."));
        (all.clone(), front(all, guide))
    }

    #[test]
    fn a_few_tools_stand_in_front_and_two_reach_the_others() {
        let (_, tools) = in_front();
        let given = tools.tools();
        let names: Vec<_> = given.iter().map(|tool| tool.name.as_str()).collect();
        // What belongs to no part yet is not lost.
        assert_eq!(names, ["list_flows", "brand_new", "noon_more", "noon_use"]);
        // Only parts of which there is something here.
        let more = &given[2];
        assert_eq!(more.properties["part"]["enum"], json!(["flows", "repeats"]));
        assert!(more.description.contains("repeats (") && !more.description.contains("missions ("));
        // The guide is only read. Whether the person is asked about the other goes by what it does.
        assert_eq!((more.looks, given[3].looks), (true, false));
    }

    #[tokio::test]
    async fn a_part_gives_its_tools_first_and_then_its_guide() {
        let (_, tools) = in_front();
        let said = tools.call("noon_more", json!({ "part": "repeats" })).await;
        let said = said.unwrap();
        let place = |words: &str| {
            said.find(words)
                .unwrap_or_else(|| panic!("{words}: {said}"))
        };
        // A small model that reads the guide first takes the tools for missing ones.
        assert!(place("noon_use") < place("- schedule_flow: What schedule_flow is for."));
        assert!(place("What schedule_flow is for.") < place("How repeats is done."));
        assert!(
            said.contains(r#""name""#) && said.contains("needed: name"),
            "{said}"
        );
        // One from another part that this one needs as well.
        assert!(said.contains("- write_flow:"), "{said}");
        // Not what is missing here.
        assert!(!said.contains("add_trigger:"), "{said}");

        let wrong = tools.call("noon_more", json!({ "part": "money" })).await;
        assert_eq!(
            wrong.unwrap_err(),
            "there is no part money. The parts are: flows, repeats"
        );
    }

    #[tokio::test]
    async fn what_stands_behind_is_asked_about_refused_and_done_as_itself() {
        let (all, tools) = in_front();
        let call = json!({ "tool": "schedule_flow", "input": { "name": "news" } });
        assert_eq!(tools.wants("noon_use", &call)[0].key, "schedule_flow");
        assert_eq!(tools.refuses("noon_use", &call).as_deref(), Some("no"));
        assert!(tools.changes_nothing("noon_use", &call));
        assert_eq!(tools.call("noon_use", call).await.as_deref(), Ok("done"));
        tools.begins("one");
        tools.allow(&[Right {
            key: "a".into(),
            says: "a".into(),
        }]);
        assert_eq!(tools.save_plan("file"), Some(Ok("saved".into())));
        assert_eq!(tools.standing().as_deref(), Some("one is running"));
        tools.ends();
        assert_eq!(
            *all.0.lock().unwrap(),
            [
                r#"wants schedule_flow {"name":"news"}"#,
                r#"refuses schedule_flow {"name":"news"}"#,
                r#"changes_nothing schedule_flow {"name":"news"}"#,
                r#"call schedule_flow {"name":"news"}"#,
                "begins one null",
                "allow a null",
                "save_plan file null",
                "ends  null",
            ]
        );
        assert_eq!(tools.looks("stop_flow"), Some(true));
        assert_eq!(tools.looks("write_flow"), Some(false));
        assert_eq!(tools.looks("noon_more"), Some(true));
        assert_eq!(tools.looks("nothing_like_it"), None);
    }

    #[tokio::test]
    async fn a_call_that_is_put_together_wrongly_is_still_understood() {
        let (all, tools) = in_front();
        for call in [
            // Small models give text where an object belongs, or leave the wrapping out.
            json!({ "tool": "stop_flow", "input": "{\"name\":\"news\"}" }),
            json!({ "tool": "stop_flow", "name": "news" }),
            json!({ "tool": "mcp__noon__stop_flow", "input": { "name": "news" } }),
        ] {
            tools.call("noon_use", call).await.unwrap();
        }
        tools
            .call("stop_flow", json!({ "name": "news" }))
            .await
            .unwrap();
        let noted = std::mem::take(&mut *all.0.lock().unwrap());
        assert_eq!(noted, [r#"call stop_flow {"name":"news"}"#; 4]);

        let none = tools.call("noon_use", json!({ "input": {} })).await;
        assert!(none.unwrap_err().contains("`tool` is needed"));
        let wrong = tools.call("noon_use", json!({ "tool": "fly" })).await;
        assert!(wrong.unwrap_err().contains("noon_more"));
        assert!(all.0.lock().unwrap().is_empty());
    }

    #[test]
    fn a_call_is_told_by_the_tool_it_stands_for() {
        let input = json!({ "tool": "write_flow", "input": { "markdown": "x" } });
        let inner = json!({ "markdown": "x" });
        assert_eq!(
            meant("mcp__noon__noon_use", &input),
            Some(("mcp__noon__write_flow".into(), inner.clone()))
        );
        assert_eq!(
            meant("noon_use", &input),
            Some(("write_flow".into(), inner))
        );
        assert_eq!(meant("mcp__noon__run_flow", &input), None);
        assert_eq!(meant("mcp__other__noon_use", &input), None);
    }
}
