//! What a chat can look for while it plans: skills and ready-made programs, on this computer
//! first and then on GitHub. Looking installs nothing, and nothing is added without a yes.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flow_app::chooser::{Candidate as Model, Pays};
use flow_app::{Asker, Conductor, Offered, OnHub};
use flow_runner::{
    ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult, Provider, Reply, Toolbox,
};
use serde_json::{json, Value};
use skill_hub::Hub;
use tokio::sync::mpsc::UnboundedSender;

mod common;
use common::{web, FakeWeb, SHA};

const NEWS: &str = "anthropics/skills/skills/zz-news-writing";
const REPORTER: &str = "claude/found/zz-reporter";

/// Stands for the reading model: everything it is shown is good.
#[derive(Default)]
struct Reading {
    asked: Arc<Mutex<usize>>,
    ideas: Arc<Mutex<Option<Value>>>,
}

/// The value of `key="..."` at the start of each block opened by `tag`.
fn ids(prompt: &str, tag: &str) -> Vec<(String, Vec<String>)> {
    let value = |block: &str, key: &str| {
        block
            .split_once(&format!("{key}=\""))
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(value, _)| value.to_string())
            .unwrap_or_default()
    };
    prompt
        .split(tag)
        .skip(1)
        .map(|block| {
            let steps = value(block, "found_for")
                .split(", ")
                .map(String::from)
                .collect();
            (value(block, "id"), steps)
        })
        .filter(|(id, _)| !id.is_empty())
        .collect()
}

impl Engine for Reading {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        // Asked what to search for, before anything is read.
        if req.prompt.contains("\nNeeds:\n") {
            let ideas = self.ideas.lock().unwrap().clone();
            return Ok(NodeResult {
                subtype: "success".into(),
                structured: Some(ideas.unwrap_or(json!({ "needs": [] }))),
                ..Default::default()
            });
        }
        *self.asked.lock().unwrap() += 1;
        let verdicts: Vec<Value> = if req.prompt.contains("<repo ") {
            ids(&req.prompt, "<repo ")
                .into_iter()
                .map(|(id, _)| {
                    json!({ "id": id, "fits": true, "quality": "good", "why": "it lists shops",
                        "name": "shop-finder", "about": "Finds shops", "setup": ["cargo --version"],
                        "run": "python main.py", "env": [], "needs": [], "warnings": [] })
                })
                .collect()
        } else {
            ids(&req.prompt, "<skill ")
                .into_iter()
                .flat_map(|(id, steps)| steps.into_iter().map(move |step| (id.clone(), step)))
                .map(|(id, step)| {
                    json!({ "id": id, "step": step, "fits": true, "quality": "good",
                        "why": "it is about news", "warnings": [] })
                })
                .collect()
        };
        Ok(NodeResult {
            subtype: "success".into(),
            structured: Some(json!({ "verdicts": verdicts })),
            ..Default::default()
        })
    }
}

/// A ready-made program on the pretend GitHub, found by search.
fn with_program(mut web: FakeWeb) -> FakeWeb {
    let api = "https://api.github.com/repos/o/shops";
    let files = [
        ("README.md", "Run `cargo --version` once."),
        ("main.py", "print('x')"),
    ];
    let tree: Vec<String> = files
        .iter()
        .map(|(path, text)| {
            format!(
                r#"{{"path":"{path}","mode":"100644","type":"blob","size":{}}}"#,
                text.len()
            )
        })
        .collect();
    let mut builder = tar::Builder::new(Vec::new());
    for (path, text) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(text.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, format!("o-shops-333/{path}"), text.as_bytes())
            .unwrap();
    }
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&builder.into_inner().unwrap()).unwrap();
    for (url, body) in [
        (api.to_string(), br#"{"default_branch":"main"}"#.to_vec()),
        (
            format!("{api}/commits/main"),
            format!(r#"{{"sha":"{SHA}"}}"#).into_bytes(),
        ),
        (
            format!("{api}/commits/{SHA}"),
            format!(r#"{{"sha":"{SHA}"}}"#).into_bytes(),
        ),
        (
            format!("{api}/git/trees/{SHA}?recursive=1"),
            format!(r#"{{"tree":[{}]}}"#, tree.join(",")).into_bytes(),
        ),
        (
            format!("https://raw.githubusercontent.com/o/shops/{SHA}/README.md"),
            files[0].1.as_bytes().to_vec(),
        ),
        (format!("{api}/tarball/{SHA}"), gz.finish().unwrap()),
    ] {
        web.pages.insert(url, body);
    }
    web.hits = vec![("o/shops", 40)];
    web
}

struct Bench {
    data: tempfile::TempDir,
    folder: tempfile::TempDir,
    conductor: Conductor,
    reads: Arc<Mutex<usize>>,
    /// What the reading model says to look for.
    ideas: Arc<Mutex<Option<Value>>>,
}

fn bench(web: FakeWeb) -> Bench {
    bench_read_by(web, "reader")
}

fn bench_read_by(web: FakeWeb, model: &str) -> Bench {
    let data = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let engine = Reading::default();
    let reads = engine.asked.clone();
    let ideas = engine.ideas.clone();
    let discovery = OnHub {
        hub: Hub::new(web),
        engine,
        model: model.into(),
        user_settings: false,
        workdir: folder.path().to_path_buf(),
        web: None,
    };
    let conductor = Conductor::new(
        data.path().to_path_buf(),
        Arc::new(|_, _| Err("nothing runs here".into())),
        Arc::new(|_| false),
        Arc::new(|_| {}),
    )
    .discovering(Arc::new(discovery));
    Bench {
        data,
        folder,
        conductor,
        reads,
        ideas,
    }
}

type Asked = Arc<Mutex<Vec<String>>>;

impl Bench {
    /// The tools of a chat whose person answers every question this way.
    fn tools(&self, yes: bool) -> (Arc<dyn Toolbox>, Asked) {
        let asked = Asked::default();
        let seen = asked.clone();
        let asker: Asker = Arc::new(move |tool: &str, _input: Value| {
            seen.lock().unwrap().push(tool.to_string());
            let (reply, answer) = tokio::sync::oneshot::channel();
            let _ = reply.send(match yes {
                true => Reply::Allow,
                false => Reply::Deny("no".into()),
            });
            answer
        });
        let folder = self.folder.path().to_path_buf();
        (self.conductor.toolbox_asking(folder, None, asker), asked)
    }

    fn skills(&self) -> PathBuf {
        self.folder.path().join(".claude").join("skills")
    }

    /// A skill about writing news that is installed already.
    fn has_news_skill(&self) {
        let here = self.skills().join("zz-local-news");
        std::fs::create_dir_all(&here).unwrap();
        let text = "---\ndescription: How we write news here\n---\nOur own rules.";
        std::fs::write(here.join("SKILL.md"), text).unwrap();
    }
}

fn needs(need: &str) -> Value {
    json!({ "needs": [need] })
}

fn said(rights: &[flow_runner::Right]) -> String {
    rights
        .iter()
        .map(|r| r.says.as_str())
        .collect::<Vec<_>>()
        .join("; ")
}

#[tokio::test]
async fn looking_lists_what_is_here_then_github_and_installs_nothing() {
    let bench = bench(web());
    bench.has_news_skill();
    let (tools, _) = bench.tools(true);

    let wider = json!({ "needs": ["write the news"], "wider": true });
    let found = tools.call("find_skills", wider).await.unwrap();

    let local = found.find("zz-local-news").expect("the installed one");
    let remote = found.find(NEWS).expect("the one on GitHub");
    assert!(local < remote, "{found}");
    assert!(found.contains("Write news"), "{found}");
    assert!(found.contains("it is about news"), "{found}");
    // One line each, never the whole text.
    assert!(!found.contains("Lead first."), "{found}");
    assert!(!found.contains("Our own rules."), "{found}");
    let installed: Vec<_> = std::fs::read_dir(bench.skills()).unwrap().collect();
    assert_eq!(installed.len(), 1);
}

#[tokio::test]
async fn what_is_here_and_does_the_job_is_not_looked_for_elsewhere() {
    let bench = bench(web());
    bench.has_news_skill();
    let told = Arc::new(Mutex::new(Vec::new()));
    let heard = told.clone();
    let tools = bench.conductor.toolbox_telling(
        bench.folder.path().to_path_buf(),
        None,
        Arc::new(|_, _| tokio::sync::oneshot::channel().1),
        Arc::new(move |line: String| heard.lock().unwrap().push(line)),
    );

    // Typed in a hurry, and still the one that is here.
    let found = tools.call("find_skills", needs("write the newss"));
    let found = found.await.unwrap();

    assert!(found.contains("zz-local-news"), "{found}");
    assert!(!found.contains(NEWS) && *bench.reads.lock().unwrap() == 0);
    // It may look further when what is here does not do.
    assert!(found.contains("wider: true"), "{found}");
    assert!(told.lock().unwrap().is_empty(), "{told:?}");

    // Only what nothing here does goes to GitHub.
    let both = json!({ "needs": ["write the news", "paint murals"] });
    let found = tools.call("find_skills", both).await.unwrap();

    let told = told.lock().unwrap().join("\n");
    assert!(
        told.contains("Looking on GitHub for: paint murals"),
        "{told}"
    );
    assert!(!told.contains("news"), "{told}");
    assert!(found.contains("zz-local-news"), "{found}");
}

#[tokio::test]
async fn an_installed_skill_is_read_by_its_name() {
    let bench = bench(web());
    bench.has_news_skill();
    let (tools, asked) = bench.tools(false);

    let text = tools.call("read_skill", json!({ "name": "zz-local-news" }));
    let text = text.await.unwrap();

    assert!(text.contains("Our own rules."), "{text}");
    assert!(!text.contains("description:"), "{text}");
    // Its scripts and templates lie beside it.
    let folder = bench.skills().join("zz-local-news");
    assert!(text.contains(&*folder.to_string_lossy()), "{text}");
    assert_eq!(tools.looks("read_skill"), Some(true));
    assert!(asked.lock().unwrap().is_empty());

    for name in ["zz-not-here", "../../secret"] {
        let why = tools.call("read_skill", json!({ "name": name })).await;
        let why = why.unwrap_err();
        assert!(why.contains(name) && why.contains("zz-local-news"), "{why}");
    }
    assert!(tools.refuses("read_skill", &json!({})).is_some());
}

#[tokio::test]
async fn looking_for_skills_and_programs_asks_nothing() {
    let bench = bench(web());
    let (tools, asked) = bench.tools(false);

    tools.call("find_skills", needs("news")).await.unwrap();
    tools.call("find_programs", needs("shops")).await.unwrap();

    assert!(asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_skill_is_added_only_after_a_yes_to_its_files() {
    let bench = bench(web());
    let (yes, asked) = bench.tools(true);
    yes.call("find_skills", needs("write the news"))
        .await
        .unwrap();
    let input = json!({ "id": NEWS });

    let card = said(&yes.wants("add_skill", &input));
    assert!(card.contains("zz-news-writing"), "{card}");
    assert!(card.contains("anthropics/skills"), "{card}");
    assert!(card.contains("SKILL.md"), "{card}");

    let (no, _) = bench.tools(false);
    let why = no.call("add_skill", input.clone()).await.unwrap_err();
    assert!(why.contains("not allowed"), "{why}");
    assert!(!bench.skills().join("zz-news-writing").exists());

    let added = yes.call("add_skill", input).await.unwrap();
    assert!(added.contains("zz-news-writing"), "{added}");
    assert!(bench
        .skills()
        .join("zz-news-writing")
        .join("SKILL.md")
        .is_file());
    assert_eq!(*asked.lock().unwrap(), ["add_skill"]);
}

#[tokio::test]
async fn a_skill_that_needs_care_says_so_in_the_list_and_on_the_card() {
    let mut web = web();
    web.hits = vec![("claude/found", 10)];
    let bench = bench(web);
    let (tools, _) = bench.tools(true);

    let found = tools.call("find_skills", needs("reporter")).await.unwrap();
    let card = said(&tools.wants("add_skill", &json!({ "id": REPORTER })));

    assert!(found.contains("needs care"), "{found}");
    assert!(card.contains("Bash"), "{card}");
}

#[tokio::test]
async fn what_was_not_found_cannot_be_added() {
    let bench = bench(web());
    let (tools, _) = bench.tools(true);

    let why = tools
        .refuses("add_skill", &json!({ "id": "o/r/x" }))
        .unwrap();
    assert!(why.contains("find_skills"), "{why}");
    let why = tools
        .refuses("add_program", &json!({ "id": "o/r" }))
        .unwrap();
    assert!(why.contains("find_programs"), "{why}");
}

#[tokio::test]
async fn looking_is_free_and_adding_is_not() {
    let bench = bench(web());
    let (tools, _) = bench.tools(true);
    let specs = tools.tools();
    let looks = |name: &str| specs.iter().find(|t| t.name == name).map(|t| t.looks);

    assert_eq!(looks("find_skills"), Some(true));
    assert_eq!(looks("find_programs"), Some(true));
    assert_eq!(looks("add_skill"), Some(false));
    assert_eq!(looks("add_program"), Some(false));

    // Where GitHub cannot be reached from, the tools are not offered.
    let plain = Conductor::new(
        bench.data.path().to_path_buf(),
        Arc::new(|_, _| Err("nothing runs here".into())),
        Arc::new(|_| false),
        Arc::new(|_| {}),
    )
    .toolbox(bench.folder.path().to_path_buf(), None);
    assert!(!plain
        .tools()
        .iter()
        .any(|t| t.name.starts_with("find_skills")));
}

#[tokio::test]
async fn a_program_is_added_after_a_yes_to_its_setup_and_is_ready_for_a_flow() {
    let bench = bench(with_program(web()));
    let (tools, _) = bench.tools(true);

    let found = tools
        .call("find_programs", needs("find shops"))
        .await
        .unwrap();
    assert!(found.contains("o/shops"), "{found}");
    assert!(found.contains("Finds shops"), "{found}");

    let input = json!({ "id": "o/shops" });
    let card = said(&tools.wants("add_program", &input));
    assert!(card.contains("cargo --version"), "{card}");
    assert!(card.contains("python main.py"), "{card}");

    let folder = bench.data.path().join("tools").join("shop-finder-3333333");
    let (no, _) = bench.tools(false);
    no.call("add_program", input.clone()).await.unwrap_err();
    assert!(!folder.exists());

    let added = tools.call("add_program", input).await.unwrap();
    assert!(folder.join(flow_core::TOOL_READY).is_file(), "{added}");

    // What it is told to write into the flow is read as the flow's tool.
    let block = added
        .split("```yaml\n")
        .nth(1)
        .and_then(|rest| rest.split("```").next())
        .expect("the lines for the flow");
    let flow = flow_core::parse(&format!(
        "---\nflowagent: 1\nname: shops\n{block}---\n```flow\nnodes:\n  - {{ id: a, type: agent, prompt: list, tools: [shop-finder] }}\nedges: []\n```\n"
    ))
    .unwrap();
    assert_eq!(flow.meta.requires.tools[0].repo, "o/shops");

    let reads = *bench.reads.lock().unwrap();
    let again = tools.call("find_programs", needs("a list of shops"));
    let again = again.await.unwrap();
    assert!(again.contains("On this computer"), "{again}");
    assert!(again.contains("wider: true") && *bench.reads.lock().unwrap() == reads);
}

fn model(provider: Provider, model: &str, pays: Pays, tools: Option<bool>) -> Model {
    Model {
        model: model.into(),
        provider,
        name: model.into(),
        pays,
        tools,
        context: Some(128_000),
        price: matches!(pays, Pays::PerUse).then_some(3.0),
    }
}

const FREE: &str = "openrouter:meta-llama/llama-3.3-70b-instruct:free";
const PLAIN: &str = "openrouter:tiny/no-tools:free";
const PAID: &str = "openrouter:anthropic/claude-sonnet-5";
const HOME: &str = "ollama:llama3.1:8b";

/// What a person with OpenRouter, Ollama and Codex has.
fn offered() -> Offered {
    let models = vec![
        model(Provider::OpenRouter, PAID, Pays::PerUse, Some(true)),
        model(Provider::OpenRouter, FREE, Pays::Free, Some(true)),
        model(Provider::OpenRouter, PLAIN, Pays::Free, Some(false)),
        model(Provider::Ollama, HOME, Pays::Local, Some(true)),
        model(Provider::Codex, "codex:", Pays::Plan, None),
    ];
    let names = |all: &[&str]| all.iter().map(|m| m.to_string()).collect::<Vec<_>>();
    Offered {
        models,
        listed: [
            (
                "openrouter".to_string(),
                names(&[
                    "anthropic/claude-sonnet-5",
                    "meta-llama/llama-3.3-70b-instruct:free",
                    "tiny/no-tools:free",
                    "google/gemini-3-flash-image",
                ]),
            ),
            ("ollama".to_string(), names(&["llama3.1:8b"])),
            ("codex".to_string(), Vec::new()),
        ]
        .into(),
        ..Default::default()
    }
}

/// A flow with one step on each model.
fn flow_on(models: &[&str]) -> Value {
    let nodes: String = models
        .iter()
        .enumerate()
        .map(|(n, model)| {
            format!("  - {{ id: s{n}, type: agent, prompt: go, model: \"{model}\" }}\n")
        })
        .collect();
    json!({ "markdown": format!("---\nflowagent: 1\nname: picks\n---\n```flow\nnodes:\n{nodes}edges: []\n```\n") })
}

#[tokio::test]
async fn models_are_listed_for_the_job_with_what_they_cost_and_can_do() {
    let bench = bench(web());
    bench.conductor.offer(offered());
    let (tools, asked) = bench.tools(true);

    let said = tools
        .call("list_models", json!({ "job": "tools" }))
        .await
        .unwrap();

    let at = |model: &str| said.find(model);
    assert!(at(FREE) < at(PAID), "{said}");
    assert!(at(HOME).is_some(), "{said}");
    // It takes no tools, and this job needs them.
    assert!(at(PLAIN).is_none(), "{said}");
    assert!(said.contains("free, uses tools, reads 128k"), "{said}");
    assert!(said.contains("on this computer"), "{said}");
    assert!(said.contains("$3 a million"), "{said}");
    let reading = tools
        .call("list_models", json!({ "job": "reading and writing" }))
        .await
        .unwrap();
    assert!(reading.contains(PLAIN), "{reading}");
    assert!(asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_flow_naming_a_model_that_is_not_there_is_refused_with_close_ones() {
    let bench = bench(web());
    bench.conductor.offer(offered());
    let (tools, _) = bench.tools(true);

    let why = tools
        .refuses(
            "write_flow",
            &flow_on(&["openrouter:meta/llama-3.3-70b-instruct"]),
        )
        .expect("refused");
    assert!(why.contains(FREE), "{why}");
    assert!(why.contains("list_models"), "{why}");

    let why = tools
        .refuses("write_flow", &flow_on(&["groq:llama-3.3-70b"]))
        .expect("refused");
    assert!(why.contains("groq is not set up"), "{why}");

    // A provider Noon no longer has is not taken for one of Claude's names.
    let why = tools
        .refuses("write_flow", &flow_on(&["opencode:opencode/big-pickle"]))
        .expect("refused");
    assert!(why.contains("OpenCode was removed"), "{why}");

    // Claude's names, a program's own choice, and what is listed all pass.
    for fine in [
        "sonnet",
        "claude:opus",
        "codex:",
        "codex:any-model",
        FREE,
        "ollama:llama3.1:8b",
        "openrouter:google/gemini-3-flash-image",
        "openrouter:anthropic/claude-sonnet-5:online",
    ] {
        assert_eq!(
            tools.refuses("write_flow", &flow_on(&[fine])),
            None,
            "{fine}"
        );
    }
}

#[tokio::test]
async fn a_flow_is_not_run_on_a_model_that_is_not_there() {
    let bench = bench(web());
    bench.conductor.offer(offered());
    let (tools, _) = bench.tools(true);
    tools.call("write_flow", flow_on(&[FREE])).await.unwrap();

    let why = tools
        .refuses(
            "run_flow",
            &json!({ "name": "picks", "model": "ollama:gemma3" }),
        )
        .expect("refused");

    assert!(why.contains("ollama:llama3.1:8b"), "{why}");
}

#[tokio::test]
async fn while_it_is_not_known_what_is_there_no_model_is_refused() {
    let bench = bench(web());
    let (tools, _) = bench.tools(true);

    assert_eq!(
        tools.refuses("write_flow", &flow_on(&["groq:llama-3.3-70b"])),
        None
    );
    assert!(!tools.tools().iter().any(|t| t.name == "list_models"));
}

#[test]
fn only_what_is_set_up_is_offered() {
    use flow_app::chooser::Connected;
    use flow_app::providers::ProviderStatus;

    let server = |id: &str, needs_key: bool, has_key: bool| ProviderStatus {
        detection: Default::default(),
        id: id.into(),
        reach: "server",
        installed: None,
        signed_in: None,
        needs_key,
        has_key,
        key_source: None,
        address: None,
        default_address: None,
        custom_address: false,
    };
    let connected = Connected {
        statuses: vec![
            server("openrouter", true, true),
            server("groq", true, false),
        ],
        ..Default::default()
    };

    let offered = Offered::of(&connected, &Default::default());

    // Its list could not be had, so its names are not checked.
    assert!(offered.listed["openrouter"].is_empty());
    assert_eq!(offered.problem("openrouter:any/model"), None);
    assert!(offered
        .problem("groq:llama")
        .unwrap()
        .contains("not set up"));
}

#[tokio::test]
async fn a_search_says_what_it_is_doing_while_it_does_it() {
    let bench = bench(web());
    let said = Arc::new(Mutex::new(Vec::new()));
    let heard = said.clone();
    let asker: Asker = Arc::new(|_: &str, _: Value| {
        let (reply, answer) = tokio::sync::oneshot::channel();
        let _ = reply.send(Reply::Allow);
        answer
    });
    let folder = bench.folder.path().to_path_buf();
    let teller = Arc::new(move |line: String| heard.lock().unwrap().push(line));
    let tools = bench.conductor.toolbox_telling(folder, None, asker, teller);

    tools
        .call("find_skills", needs("write the news"))
        .await
        .unwrap();

    let said = said.lock().unwrap().join("\n");
    assert!(said.contains("Looking on GitHub for: write news"), "{said}");
    assert!(said.contains("Reading"), "{said}");
}

/// A paid service and a program that is named, as a reading model might know them.
fn knows() -> Value {
    json!({ "needs": [{ "step": "need-1", "queries": ["shop list"], "tools": [
        { "name": "Wire", "repo": "", "url": "https://wire.example", "paid": true,
          "about": "Sells lists of shops." },
    ] }] })
}

#[tokio::test]
async fn what_noon_cannot_install_is_told_with_its_address_and_that_it_costs() {
    let bench = bench(with_program(web()));
    *bench.ideas.lock().unwrap() = Some(knows());
    let (tools, _) = bench.tools(true);

    for name in ["find_programs", "find_skills"] {
        let answer = tools.call(name, needs("list shops")).await.unwrap();
        assert!(answer.contains("Also found"), "{name}: {answer}");
        assert!(
            answer.contains("- Wire (paid): Sells lists of shops. https://wire.example"),
            "{name}: {answer}"
        );
        assert!(!answer.contains("Nothing was found"), "{name}: {answer}");
    }
}

#[tokio::test]
async fn with_no_way_to_search_the_web_that_is_said_and_how_to_get_one() {
    let bench = bench_read_by(with_program(web()), "groq:llama");
    let (tools, _) = bench.tools(true);

    let answer = tools
        .call("find_programs", needs("list shops"))
        .await
        .unwrap();

    assert!(answer.contains("The web was not searched"), "{answer}");
    assert!(answer.contains("Obscura"), "{answer}");
}

#[test]
fn an_added_services_models_can_be_picked_and_are_paid_by_use() {
    use flow_app::chooser::{candidates, Connected, Pays};
    use flow_app::providers::{ModelInfo, ProviderStatus};

    let added = flow_runner::Provider::from_id("custom.inferway").unwrap();
    let connected = Connected {
        statuses: vec![ProviderStatus {
            detection: Default::default(),
            id: "custom.inferway".into(),
            reach: "server",
            installed: None,
            signed_in: None,
            needs_key: true,
            has_key: true,
            key_source: None,
            address: None,
            default_address: None,
            custom_address: false,
        }],
        lists: vec![(
            added,
            vec![ModelInfo {
                id: "qwen/q".into(),
                name: "qwen/q".into(),
                free: false,
                tools: None,
                context: None,
                input_price: Some(0.03),
                output_price: Some(0.18),
                note: None,
                takes: Vec::new(),
                gives: Vec::new(),
            }],
        )],
        ..Default::default()
    };

    let found = candidates(&connected);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].model, "custom.inferway:qwen/q");
    assert_eq!(found[0].pays, Pays::PerUse);
    let offered = Offered::of(&connected, &Default::default());
    assert_eq!(offered.problem("custom.inferway:qwen/q"), None);
    assert!(offered
        .problem("custom.elsewhere:a/b")
        .unwrap()
        .contains("not set up"));
}

fn proposed(bindings: &str) -> flow_core::Flow {
    flow_core::parse(&format!("---\nflowagent: 1\nname: Shops\nbindings:\n  lookup: {bindings}\n---\n\x60\x60\x60flow\nnodes:\n  - {{ id: lookup, type: agent, prompt: Find shops }}\n  - {{ id: confirm, type: checkpoint, message: Review results }}\nedges: [lookup -> confirm]\n\x60\x60\x60\n")).unwrap()
}

#[tokio::test]
async fn review_installs_exact_revisions_and_persists_both_assignments() {
    let bench = bench(with_program(web()));
    let (tools, _) = bench.tools(true);
    tools
        .call("find_skills", needs("write the news"))
        .await
        .unwrap();
    tools
        .call("find_programs", needs("find shops"))
        .await
        .unwrap();
    let reads = *bench.reads.lock().unwrap();
    tools
        .call("find_programs", needs("find shops"))
        .await
        .unwrap();
    assert_eq!(*bench.reads.lock().unwrap(), reads);
    let proposal = proposed(&format!(
        "{{card: search, skills: [{NEWS}], programs: [o/shops]}}"
    ));
    let folder = bench.folder.path();
    let review = bench
        .conductor
        .review_flow(folder, proposal.clone(), None)
        .unwrap();
    assert_eq!(review.assignments.iter().filter(|a| a.pending).count(), 2);
    assert!(review.ready().is_err());
    let review = bench
        .conductor
        .review_flow(folder, proposal.clone(), None)
        .unwrap();
    let answer = format!(
        "Here is the proposal.\n{}",
        flow_core::to_markdown(&proposal).unwrap()
    );
    let mut base = proposal.clone();
    base.meta.permissions = vec!["WebFetch".into(), "WebSearch".into()];
    let preview = bench
        .conductor
        .review_answer(folder, &answer, Some(&base))
        .unwrap();
    let previous = preview.assignments.into_iter().find(|a| a.pending).unwrap();
    base.meta.description = "Edited since preview".into();
    assert!(bench
        .conductor
        .install_assignment(folder, &answer, Some(&base), previous)
        .await
        .unwrap_err()
        .contains("changed"));
    for assignment in review.assignments.into_iter().filter(|a| a.pending) {
        let mut stale = assignment.clone();
        stale.revision = "changed".into();
        assert!(bench
            .conductor
            .install_assignment(folder, &answer, None, stale)
            .await
            .is_err());
        bench
            .conductor
            .install_assignment(folder, &answer, None, assignment)
            .await
            .unwrap();
    }
    bench.conductor.reset();
    let flow = bench
        .conductor
        .review_flow(folder, proposal, None)
        .unwrap()
        .ready()
        .unwrap();
    assert!(flow.meta.bindings.is_empty());
    assert!(flow.meta.permissions.contains(&"WebSearch".into()));
    assert_eq!(flow.meta.requires.skills.len(), 1);
    assert_eq!(flow.meta.requires.tools.len(), 1);
    let file = folder.join("saved.md");
    flow_app::write_flow(&file, &flow).unwrap();
    let saved = flow_app::read_flow(&file).unwrap();
    assert_eq!(saved, flow);
    let flow_core::NodeKind::Agent(agent) = &saved.graph.nodes[0].kind else {
        panic!()
    };
    assert_eq!(agent.skills, ["zz-news-writing"]);
    assert_eq!(agent.tools, [saved.meta.requires.tools[0].name.clone()]);
    assert!(flow_core::validate(&saved).is_ok());
}

#[test]
fn a_research_card_may_open_pages_and_nothing_more() {
    let bench = bench(web());
    let look = |flow| {
        let review = bench.conductor.review_flow(bench.folder.path(), flow, None);
        review.unwrap().ready().unwrap()
    };
    let mut flow = proposed("{card: research}");
    let flow_core::NodeKind::Agent(agent) = &mut flow.graph.nodes[0].kind else {
        panic!()
    };
    // Words that would make any other step a search.
    agent.prompt = "Research the web for shops".into();
    let done = look(flow.clone());
    assert_eq!(done.meta.permissions, ["Browse"]);
    let flow_core::NodeKind::Agent(agent) = &done.graph.nodes[0].kind else {
        panic!()
    };
    assert_eq!(agent.preset.as_deref(), Some("research"));
    // A site the author chose is not widened.
    flow.meta.permissions = vec!["Browse(shop.example)".into()];
    assert_eq!(look(flow).meta.permissions, ["Browse(shop.example)"]);
}

#[test]
fn generated_steps_cannot_fake_native_controls_or_target_deleted_nodes() {
    let bench = bench(web());
    for card in ["parallel", "debate", "approval", "loop", "flow"] {
        let flow = proposed(&format!("{{card: {card}}}"));
        let error = bench
            .conductor
            .review_flow(bench.folder.path(), flow, None)
            .unwrap_err();
        assert!(error.contains("native"), "{error}");
    }
    let mut stale = proposed("{card: files}");
    stale.graph.nodes.remove(0);
    assert!(bench
        .conductor
        .review_flow(bench.folder.path(), stale, None)
        .is_err());
}

#[tokio::test]
async fn lead_proposal_reuses_native_steps_and_keeps_email_behind_a_checkpoint() {
    let bench = bench(with_program(web()));
    let (tools, _) = bench.tools(true);
    tools
        .call("find_skills", needs("write the news"))
        .await
        .unwrap();
    tools
        .call("find_programs", needs("find shops"))
        .await
        .unwrap();
    let markdown = r#"---
flowagent: 1
name: Find leads
bindings:
  lookup: {card: search, programs: [o/shops]}
  verify: {card: search}
  personalize: {skills: [NEWS_ID]}
  confirm: {card: approval}
---
```flow
nodes:
  - {id: start, type: split}
  - {id: lookup, type: agent, prompt: Find shops in public listings}
  - {id: verify, type: agent, prompt: Research potential leads in trade publications}
  - {id: compare, type: merge}
  - {id: weigh, type: debate, participants: [{role: Sales}, {role: Reviewer}], prompt: Shortlist leads}
  - {id: personalize, type: agent, prompt: Write personalized introductions}
  - {id: confirm, type: checkpoint, message: Approve recipients and emails?}
  - {id: send, type: agent, prompt: Send approved emails only}
edges: [start -> lookup, start -> verify, lookup -> compare, verify -> compare, compare -> weigh, weigh -> personalize, personalize -> confirm, confirm -> send]
```
"#.replace("NEWS_ID", NEWS);
    let folder = bench.folder.path();
    let review = bench
        .conductor
        .review_answer(folder, &markdown, None)
        .unwrap();
    assert_eq!(review.assignments.iter().filter(|a| a.pending).count(), 2);
    assert_eq!(
        review
            .assignments
            .iter()
            .filter(|a| a.id == "search")
            .count(),
        2
    );
    for item in review.assignments.into_iter().filter(|a| a.pending) {
        bench
            .conductor
            .install_assignment(folder, &markdown, None, item)
            .await
            .unwrap();
    }
    let graph = bench
        .conductor
        .review_answer(folder, &markdown, None)
        .unwrap()
        .ready()
        .unwrap();
    tools.save_plan(&markdown).unwrap().unwrap();
    let library = flow_app::Library::new(bench.data.path());
    let saved = library.find("Find leads").unwrap();
    assert_eq!(graph, saved);
    tools
        .call(
            "write_flow",
            json!({"markdown": markdown, "overwrite": true}),
        )
        .await
        .unwrap();
    assert_eq!(library.find("Find leads").unwrap(), graph);
    assert_eq!(library.list().len(), 1);
    assert!(graph.meta.permissions.contains(&"WebFetch".into()));
    assert!(matches!(
        graph.graph.nodes[6].kind,
        flow_core::NodeKind::Checkpoint(_)
    ));
    assert!(
        matches!(&graph.graph.nodes[1].kind, flow_core::NodeKind::Agent(a) if a.tools.len() == 1)
    );
    assert!(
        matches!(&graph.graph.nodes[5].kind, flow_core::NodeKind::Agent(a) if a.skills.len() == 1)
    );
}

#[test]
fn missing_connector_stays_visible_but_is_not_runnable() {
    let bench = bench(web());
    let mut proposal = proposed("{card: assistant}");
    if let flow_core::NodeKind::Agent(agent) = &mut proposal.graph.nodes[0].kind {
        agent.mcp = vec!["zz-missing-mail".into()];
    }
    let text = flow_core::to_markdown(&proposal).unwrap();
    let review = bench
        .conductor
        .review_answer(bench.folder.path(), &text, None)
        .unwrap();
    assert!(review
        .assignments
        .iter()
        .any(|a| a.kind == "setup" && a.step == "lookup"));
    assert!(review.ready().is_err());
}

#[tokio::test]
async fn saved_research_attaches_to_a_new_graph_even_if_the_model_omits_bindings() {
    let bench = bench(with_program(web()));
    let (tools, _) = bench.tools(true);
    tools
        .call("find_programs", needs("find shops"))
        .await
        .unwrap();
    let mut flow = proposed("{card: assistant}");
    flow.meta.bindings.clear();
    let source = flow_core::to_markdown(&flow).unwrap();
    bench.conductor.reset();
    let review = bench
        .conductor
        .review_flow(bench.folder.path(), flow, None)
        .unwrap();
    assert!(review
        .assignments
        .iter()
        .any(|a| a.id == "o/shops" && a.step == "lookup" && a.pending));
    assert!(review.ready().is_err());
    let reviewed = bench
        .conductor
        .review_answer(bench.folder.path(), &source, None)
        .unwrap();
    let item = reviewed
        .assignments
        .into_iter()
        .find(|a| a.id == "o/shops")
        .unwrap();
    assert!(item.reason.is_some());
    bench
        .conductor
        .install_assignment(bench.folder.path(), &source, None, item)
        .await
        .unwrap();
    let saved = bench
        .conductor
        .review_answer(bench.folder.path(), &source, None)
        .unwrap()
        .ready()
        .unwrap();
    assert_eq!(saved.meta.requires.tools.len(), 1);
}

#[test]
fn ordinary_assistants_do_not_replace_native_controls_or_service_connections() {
    let b = bench(web());
    let review = |prompt: &str| {
        let mut flow = proposed("{card: assistant}");
        let flow_core::NodeKind::Agent(a) = &mut flow.graph.nodes[0].kind else {
            panic!()
        };
        a.prompt = prompt.into();
        b.conductor.review_flow(b.folder.path(), flow, None)
    };
    for (prompt, card) in [
        ("Search online for cafes", "search"),
        ("Review the code for bugs", "code"),
        ("Organize files by date", "files"),
    ] {
        let flow = review(prompt).unwrap().ready().unwrap();
        let reloaded = flow_core::parse(&flow_core::to_markdown(&flow).unwrap()).unwrap();
        let flow_core::NodeKind::Agent(a) = &reloaded.graph.nodes[0].kind else {
            panic!()
        };
        assert_eq!(a.preset.as_deref(), Some(card));
    }
    for prompt in [
        "Ask me to approve this",
        "Run a debate over {{inputs.topic}}",
        "Loop over each invoice",
        "Run the saved flow X",
    ] {
        assert!(review(prompt).unwrap_err().contains("native"));
    }
    let missing = review("Post the digest to Slack").unwrap();
    assert!(missing
        .assignments
        .iter()
        .any(|a| a.kind == "setup" && a.id == "slack"));
    assert!(missing.ready().is_err());
    std::fs::write(
        b.data.path().join("connectors.json"),
        r#"{"slack":{"url":"https://example.org/mcp"}}"#,
    )
    .unwrap();
    let ready = review("Post the digest to Slack").unwrap().ready().unwrap();
    assert_eq!(ready.meta.requires.mcp[0].name, "slack");
    let flow_core::NodeKind::Agent(a) = &ready.graph.nodes[0].kind else {
        panic!()
    };
    assert_eq!(a.mcp, ["slack"]);
    assert!(review("Draft a note about posting to Slack")
        .unwrap()
        .ready()
        .unwrap()
        .meta
        .requires
        .mcp
        .is_empty());
}

#[tokio::test]
async fn both_chat_engines_can_ask_without_granting_tool_permissions() {
    let b = bench(web());
    let asker: Asker = Arc::new(|tool, input| {
        assert_eq!(tool, "ask_user");
        assert_eq!(input["questions"][0]["question"], "Audience?");
        let (tx, rx) = tokio::sync::oneshot::channel();
        tx.send(Reply::Answers(r#"{"Audience?":"Shops and cafes"}"#.into()))
            .unwrap();
        rx
    });
    let hands = b
        .conductor
        .toolbox_asking(b.folder.path().into(), None, asker);
    assert!(hands
        .tools()
        .iter()
        .any(|s| s.name == "ask_user" && s.looks));
    let answer = hands
        .call("ask_user", json!({"questions":[{"question":"Audience?"}]}))
        .await
        .unwrap();
    assert_eq!(answer, r#"{"Audience?":"Shops and cafes"}"#);
    assert!(hands
        .call("ask_user", json!({"questions":[]}))
        .await
        .is_err());
}

#[tokio::test]
async fn a_specialized_write_looks_for_skills_but_never_installs_on_its_own() {
    let bench = bench(with_program(web()));
    let (tools, asked) = bench.tools(true);
    let file = flow_core::to_markdown(&proposed("{card: assistant}"))
        .unwrap()
        .replace("Find shops", "Find sales leads for private@example.com");
    let result = tools.call("write_flow", json!({"markdown":file})).await;
    assert!(result.is_err(), "{result:?}");
    assert!(asked.lock().unwrap().is_empty());
    assert!(*bench.reads.lock().unwrap() > 0);
    let review = bench
        .conductor
        .review_answer(bench.folder.path(), &file, None)
        .unwrap();
    assert!(review
        .assignments
        .iter()
        .any(|a| a.step == "lookup" && a.pending));
    assert!(review.ready().is_err());
}

#[test]
fn native_research_does_not_collect_unrelated_global_skills() {
    let b = bench(web());
    let dir = b.skills().join("zz-shops-lookup");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("SKILL.md"),
        "---\ndescription: Find shops\n---\nDetails",
    )
    .unwrap();
    let review = b
        .conductor
        .review_flow(b.folder.path(), proposed("{card: search}"), None)
        .unwrap();
    assert!(review.assignments.iter().any(|a| a.id == "search"));
    assert!(!review.assignments.iter().any(|a| a.kind == "skill"));
}

#[test]
fn local_description_can_match_without_a_name_in_the_prompt() {
    let b = bench(web());
    let dir = b.skills().join("zz-shops-lookup");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("SKILL.md"),
        "---\ndescription: Find shops\n---\nDetails",
    )
    .unwrap();
    let r = b
        .conductor
        .review_flow(b.folder.path(), proposed("{card: assistant}"), None)
        .unwrap();
    assert!(r
        .assignments
        .iter()
        .any(|a| a.step == "lookup" && a.id == "zz-shops-lookup" && !a.pending));
}

#[tokio::test]
async fn a_paid_or_cooling_route_cannot_bypass_review_during_a_write() {
    let b = bench(web());
    let mut pool = offered();
    pool.resting = flow_app::Resting::in_dir(b.data.path());
    pool.resting.put(FREE, flow_runner::unix_now() + 600);
    b.conductor.offer(pool);
    let input = flow_on(&[FREE, PAID]);
    let review = b
        .conductor
        .review_checked(b.folder.path(), input["markdown"].as_str().unwrap(), None)
        .await
        .unwrap();
    assert!(review
        .assignments
        .iter()
        .any(|a| a.step == "s0" && a.pending && a.detail.contains("again in about 10 minutes")));
    assert!(review
        .assignments
        .iter()
        .any(|a| a.step == "s1" && a.pending && a.detail.contains("charge")));
    assert!(review.ready().is_err());
    let (tools, _) = b.tools(true);
    assert!(tools.call("write_flow", input).await.is_err());
}
