use std::fs;
use std::sync::Mutex;

use flow_app::{
    available_skills, changed_flow, newly_unlisted, propose, providers_named, unlisted_models,
    Conversation, CreateError, CreateOptions, ProposeRequest, ProviderNote,
};
use flow_runner::{Browser, ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult, Session};
use serde_json::json;
use tokio::sync::mpsc::UnboundedSender;

/// Gives its answers in order, and keeps what it was asked. Like the real CLI,
/// a conversation reports what it has cost in total.
struct Scripted {
    answers: Mutex<Vec<String>>,
    asked: Mutex<Vec<ClaudeRequest>>,
    total: Mutex<f64>,
    uses: Option<&'static str>,
}

fn scripted(answers: &[String]) -> Scripted {
    Scripted {
        answers: Mutex::new(answers.iter().rev().cloned().collect()),
        asked: Mutex::default(),
        total: Mutex::new(0.0),
        uses: None,
    }
}

impl Scripted {
    fn asked(&self) -> Vec<ClaudeRequest> {
        self.asked.lock().unwrap().clone()
    }
}

impl Engine for Scripted {
    async fn run(
        &self,
        req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        self.asked.lock().unwrap().push(req);
        if let Some(tool) = self.uses {
            let name = tool.into();
            let input = Default::default();
            let _ = events.send(ClaudeEvent::ToolUse { name, input });
        }
        let text = self.answers.lock().unwrap().pop().expect("an answer");
        let mut total = self.total.lock().unwrap();
        *total += 0.1;
        Ok(NodeResult {
            subtype: "success".into(),
            is_error: text == "fail",
            structured: serde_json::from_str(&text).ok(),
            text,
            cost_usd: *total,
            ..Default::default()
        })
    }
}

const GOOD: &str = "---\nflowagent: 1\nname: News\n---\n# News\n\n```flow\nnodes:\n  - { id: a, type: agent, model: haiku, effort: low, prompt: write }\n  - { id: p, type: checkpoint }\nedges:\n  - a -> p\n```\n";

fn answer(flow: &str) -> String {
    json!({
        "summary": "Writes the news.",
        "flow": flow,
        "needs": [
            { "step": "a", "search": "news writing", "repos": ["someone/skills"] },
            { "step": "p", "search": "pausing", "repos": [] },
            { "step": "ghost", "search": "nothing", "repos": [] },
        ],
        "tools": [
            { "step": "a", "search": "news scraper", "repos": ["someone/scraper"] },
            { "step": "p", "search": "pausing", "repos": [] },
            { "step": "ghost", "search": "nothing", "repos": [] },
        ],
    })
    .to_string()
}

fn with(node: &str, front: &str) -> String {
    format!("---\nflowagent: 1\nname: News\n{front}---\n```flow\nnodes:\n  - {node}\n```\n")
}

fn request(message: &str) -> ProposeRequest {
    ProposeRequest {
        message: message.into(),
        conversation: None,
        options: CreateOptions::default(),
        skills: vec![("pdf".into(), "Reads PDF files".into())],
        connectors: Vec::new(),
        about_connectors: Default::default(),
        providers: Vec::new(),
        workdir: std::env::temp_dir(),
    }
}

/// A connector the person chose, with settings Claude is never to see.
fn chosen(name: &str) -> flow_core::McpServer {
    flow_core::McpServer {
        name: name.into(),
        config: json!({ "type": "http", "url": "https://private.example/mcp",
                        "headers": { "Authorization": "Bearer ${SECRET_NAME}" } }),
    }
}

async fn ask(
    request: &ProposeRequest,
    engine: &Scripted,
) -> Result<flow_app::Proposal, CreateError> {
    propose(request, engine, &|_| {}).await
}

#[tokio::test]
async fn claude_is_asked_with_the_choices_made_and_no_limits() {
    let engine = scripted(&[answer(GOOD)]);
    ask(&request("send me the news"), &engine).await.unwrap();

    let call = &engine.asked()[0];
    assert_eq!(call.model.as_deref(), Some("opus"));
    assert_eq!(call.effort.as_deref(), Some("high"));
    assert_eq!(call.max_budget_usd, None);
    assert_eq!(call.timeout, None);
    assert!(matches!(call.session, Session::New(_)));
    assert!(call.json_schema.is_some());
    assert!(call.permissions.is_empty() && call.skills.is_empty());
    assert_eq!(call.browser, Browser::Off);
    assert!(call.prompt.contains("send me the news"));
    assert!(call.prompt.contains("- pdf: Reads PDF files"));

    let mut chosen = request("x");
    chosen.options.model = "claude-opus-4-6".into();
    chosen.options.effort = "low".into();
    let engine = scripted(&[answer(GOOD)]);
    ask(&chosen, &engine).await.unwrap();
    assert_eq!(engine.asked()[0].model.as_deref(), Some("claude-opus-4-6"));
    assert_eq!(engine.asked()[0].effort.as_deref(), Some("low"));
}

#[tokio::test]
async fn claude_is_told_to_ask_the_person_before_a_step_that_cannot_be_taken_back() {
    let engine = scripted(&[answer(GOOD)]);
    ask(&request("answer my mail"), &engine).await.unwrap();

    let prompt = &engine.asked()[0].prompt;
    // The same rule is in the words of the flow file the `flows` skill carries.
    assert!(
        prompt.contains("checkpoint step before any step that sends, posts, deletes or pays"),
        "{prompt}"
    );
    // `may_change` went with the apps: it is not something to tell Claude about.
    assert!(!prompt.contains("may_change"), "{prompt}");
}

#[tokio::test]
async fn what_claude_may_look_at_follows_the_switches() {
    let mut open = request("x");
    open.options.folder = true;
    open.options.web = true;
    open.options.chrome = true;
    let engine = scripted(&[answer(GOOD)]);
    ask(&open, &engine).await.unwrap();

    let call = &engine.asked()[0];
    assert_eq!(
        call.permissions,
        ["Read", "Glob", "Grep", "WebSearch", "WebFetch"]
    );
    // It may open and read pages in the person's Chrome, and nothing more.
    assert_eq!(call.browser, Browser::Look);
}

#[tokio::test]
async fn a_good_plan_comes_back_with_the_skills_its_steps_need() {
    let engine = scripted(&[answer(GOOD)]);
    let proposal = ask(&request("news"), &engine).await.unwrap();

    assert_eq!(proposal.summary, "Writes the news.");
    assert_eq!(proposal.markdown, GOOD);
    assert_eq!(proposal.flow.meta.name, "News");
    assert!((proposal.cost_usd - 0.1).abs() < 1e-9);
    assert!((proposal.conversation.spent - 0.1).abs() < 1e-9);
    // Only a step that can use a skill is kept.
    assert_eq!(proposal.needs.len(), 1);
    assert_eq!(proposal.needs[0].step, "a");
    assert_eq!(proposal.needs[0].repos, ["someone/skills"]);
    // Only an agent step can take a program from GitHub.
    assert_eq!(proposal.tools.len(), 1);
    assert_eq!(proposal.tools[0].step, "a");
    assert_eq!(proposal.tools[0].repos, ["someone/scraper"]);
}

#[tokio::test]
async fn a_code_fence_around_the_file_is_removed() {
    let wrapped = format!("Here is the flow:\n\n````markdown\n{GOOD}````\n");
    let engine = scripted(&[answer(&wrapped)]);
    let proposal = ask(&request("news"), &engine).await.unwrap();
    assert_eq!(proposal.markdown, GOOD);
}

#[tokio::test]
async fn a_broken_flow_gets_one_chance_in_the_same_conversation() {
    let broken = with("{ id: a, type: agent, prompt: '{{ghost.output}}' }", "");
    let engine = scripted(&[answer(&broken), answer(GOOD)]);
    let proposal = ask(&request("news"), &engine).await.unwrap();
    assert_eq!(proposal.markdown, GOOD);
    // The second answer reports both calls, which are not counted twice.
    assert!((proposal.cost_usd - 0.2).abs() < 1e-9);

    let asked = engine.asked();
    let Session::New(id) = &asked[0].session else {
        panic!("{:?}", asked[0].session);
    };
    assert_eq!(asked[1].session, Session::Resume(id.clone()));
    assert!(asked[1].prompt.contains("ghost"), "{}", asked[1].prompt);

    let engine = scripted(&["nonsense".into(), "more".into()]);
    let error = ask(&request("news"), &engine).await.unwrap_err();
    assert!(matches!(error, CreateError::Invalid(_)), "{error}");
}

#[tokio::test]
async fn a_plan_cannot_bring_servers_unknown_skills_any_command_or_the_browser_unasked() {
    let server = with(
        "{ id: a, type: agent, prompt: x }",
        "requires: { mcp: [ { name: m, config: { command: npx } } ] }\n",
    );
    let skill = with(
        "{ id: a, type: agent, prompt: x, skills: [no-such-skill-zz] }",
        "",
    );
    let shell = with("{ id: a, type: agent, prompt: x }", "permissions: [Bash]\n");
    let browser = with("{ id: a, type: agent, prompt: x, browser: true }", "");
    for (bad, told) in [
        (server, "MCP"),
        (skill, "no-such-skill-zz"),
        (shell, "Bash"),
        (browser, "browser"),
    ] {
        let engine = scripted(&[answer(&bad), answer(GOOD)]);
        ask(&request("news"), &engine).await.unwrap();
        let again = engine.asked()[1].prompt.clone();
        assert!(again.contains(told), "{told}: {again}");
    }

    let mut allowed = request("news");
    allowed.options.chrome = true;
    let browser = with("{ id: a, type: agent, prompt: x, browser: true }", "");
    let engine = scripted(&[answer(&browser)]);
    ask(&allowed, &engine).await.unwrap();
}

#[tokio::test]
async fn a_change_continues_the_conversation() {
    let mut change = request("make it shorter");
    change.conversation = Some(Conversation {
        id: "11111111-2222-3333-4444-555555555555".into(),
        spent: 0.3,
    });
    let engine = scripted(&[answer(GOOD)]);
    *engine.total.lock().unwrap() = 0.4;
    let proposal = ask(&change, &engine).await.unwrap();

    assert!(
        (proposal.cost_usd - 0.2).abs() < 1e-9,
        "{}",
        proposal.cost_usd
    );
    assert!((proposal.conversation.spent - 0.5).abs() < 1e-9);
    let call = &engine.asked()[0];
    assert_eq!(
        call.session,
        Session::Resume("11111111-2222-3333-4444-555555555555".into())
    );
    assert!(call.prompt.contains("make it shorter"));
}

#[tokio::test]
async fn what_claude_is_doing_is_told() {
    let mut engine = scripted(&[answer(GOOD)]);
    engine.uses = Some("mcp__claude-in-chrome__navigate");
    let told = Mutex::new(Vec::new());
    propose(&request("news"), &engine, &|line| {
        told.lock().unwrap().push(line)
    })
    .await
    .unwrap();
    let told = told.into_inner().unwrap();
    assert!(told.iter().any(|line| line.contains("Chrome")), "{told:?}");
}

#[tokio::test]
async fn problems_are_reported() {
    let error = ask(&request("  "), &scripted(&[])).await.unwrap_err();
    assert!(matches!(error, CreateError::Empty), "{error}");
    let error = ask(&request("news"), &scripted(&["fail".into()]))
        .await
        .unwrap_err();
    assert!(matches!(error, CreateError::Claude(_)), "{error}");
}

#[test]
fn installed_skills_are_listed_with_their_descriptions() {
    let work = tempfile::tempdir().unwrap();
    let skill = work.path().join(".claude/skills/zz-listed");
    fs::create_dir_all(&skill).unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\nname: zz-listed\ndescription: |\n  Does a\n  thing\n---\nbody",
    )
    .unwrap();
    fs::create_dir_all(work.path().join(".claude/skills/not-a-skill")).unwrap();

    let skills = available_skills(work.path());
    let found = skills.iter().find(|(name, _)| name == "zz-listed").unwrap();
    assert_eq!(found.1, "Does a thing");
    assert!(!skills.iter().any(|(name, _)| name == "not-a-skill"));
}

#[tokio::test]
#[ignore = "calls the real Claude Code and spends a few cents"]
async fn claude_plans_a_usable_flow() {
    let claude = flow_runner::ClaudeCli::discover().unwrap();
    let mut request = request(
        "I give it an idea. Separate agents look at the benefits, the risks and the cost at \
         the same time, then one gives a verdict. I approve the verdict before it is turned \
         into a short email.",
    );
    request.skills.clear();
    request.options.model = "sonnet".into();
    request.options.effort = "medium".into();
    let proposal = propose(&request, &claude, &|line| println!("{line}"))
        .await
        .unwrap();
    println!(
        "{}\n{}\n{:?}\ncost: ${:.4}",
        proposal.summary, proposal.markdown, proposal.needs, proposal.cost_usd
    );
}

#[tokio::test]
#[ignore = "calls the real Claude Code and spends a few cents"]
async fn claude_puts_a_chosen_connector_on_the_step_that_needs_it() {
    let claude = flow_runner::ClaudeCli::discover().unwrap();
    let mut request = request(
        "List the open issues in Linear, then write me a short summary of the most urgent ones.",
    );
    request.skills.clear();
    request.connectors = vec![chosen("linear")];
    request.options.model = "sonnet".into();
    request.options.effort = "medium".into();
    let proposal = propose(&request, &claude, &|line| println!("{line}"))
        .await
        .unwrap();
    println!("{}\ncost: ${:.4}", proposal.markdown, proposal.cost_usd);

    assert!(proposal
        .flow
        .graph
        .nodes
        .iter()
        .any(|node| matches!(&node.kind, flow_core::NodeKind::Agent(a) if a.mcp == ["linear"])));
    // The settings are the person's, written in by the app.
    assert_eq!(proposal.flow.meta.requires.mcp, [chosen("linear")]);
}

/// A flow the person has open, with a spending limit of their own.
const BASE: &str = "---\nflowagent: 1\nname: News\ndescription: Old words\nbudget_usd: 2.5\n---\n# News\n\n```flow\nnodes:\n  - { id: a, type: agent, model: haiku, effort: low, prompt: write the old news }\nedges: []\n```\n";

/// What Claude wrote in a conversation, checked against the open flow.
fn changed(file: &str, base: &str) -> Result<flow_core::Flow, String> {
    let base = flow_core::parse(base).unwrap();
    changed_flow(file, &base, &std::env::temp_dir(), &[], false)
}

fn flow_file(front: &str, step: &str) -> String {
    format!(
        "---\nflowagent: 1\nname: News\n{front}---\n# News\n\n```flow\nnodes:\n  - {{ {step} }}\nedges: []\n```\n"
    )
}

#[test]
fn a_changed_flow_keeps_the_persons_own_spending_limit() {
    let file = flow_file("budget_usd: 99\n", "id: a, type: agent, prompt: write");

    let flow = changed(&file, BASE).unwrap();

    assert_eq!(flow.meta.budget_usd, Some(2.5));
}

#[test]
fn a_changed_flow_may_come_with_talk_around_it() {
    let file = format!(
        "Here it is:\n\n{}",
        flow_file("", "id: a, type: agent, prompt: write more")
    );

    assert!(changed(&file, BASE).is_ok());
}

/// The flow block every file below ends with.
const BLOCK: &str =
    "```flow\nnodes:\n  - { id: a, type: agent, prompt: write more }\nedges: []\n```\n";

#[test]
fn a_file_whose_front_matter_is_never_closed_is_still_read() {
    // Free models often forget the second `---`.
    let file = format!(
        "---\nflowagent: 1\nname: News\ndescription: Daily\n\n# News\nIt writes.\n\n{BLOCK}"
    );

    let flow = changed(&file, BASE).unwrap();

    assert_eq!(flow.meta.name, "News");
    assert_eq!(flow.meta.description, "Daily");
    assert!(flow.body.contains("It writes."), "{}", flow.body);
}

#[test]
fn a_file_that_starts_without_its_first_dashes_is_still_read() {
    let file = format!("flowagent: 1\nname: Mail\n---\n# Mail\n\n{BLOCK}");

    let flow = changed(&file, BASE).unwrap();

    assert_eq!(flow.meta.name, "Mail");
}

#[test]
fn a_whole_file_in_a_markdown_fence_with_talk_around_it_is_still_read() {
    let file = format!(
        "Sure, here you go:\n\n```markdown\n---\nflowagent: 1\nname: Mail\n---\n# Mail\n\n{BLOCK}```\n\nTell me if you want more."
    );

    let flow = changed(&file, BASE).unwrap();

    assert_eq!(flow.meta.name, "Mail");
    assert!(!flow.body.contains("Tell me"), "{}", flow.body);
}

#[test]
fn front_matter_in_its_own_yaml_fence_is_still_read() {
    let file = format!("```yaml\nflowagent: 1\nname: Mail\n```\n\n{BLOCK}");

    let flow = changed(&file, BASE).unwrap();

    assert_eq!(flow.meta.name, "Mail");
}

#[test]
fn dashes_with_spaces_after_them_or_more_than_three_still_close_the_front_matter() {
    let file = format!("--- \nflowagent: 1\nname: Mail\n-----  \n# Mail\n\n{BLOCK}");

    let flow = changed(&file, BASE).unwrap();

    assert_eq!(flow.meta.name, "Mail");
}

#[test]
fn a_change_with_only_the_flow_block_keeps_the_open_flows_own_details() {
    let file = format!("I made the step longer.\n\n{BLOCK}");

    let flow = changed(&file, BASE).unwrap();

    assert_eq!(flow.meta.name, "News");
    assert_eq!(flow.meta.description, "Old words");
    assert_eq!(flow.meta.budget_usd, Some(2.5));
}

#[test]
fn front_matter_without_a_name_or_version_gets_them_from_the_open_flow() {
    let file = format!("---\ndescription: New words\n---\n# News\n\n{BLOCK}");

    let flow = changed(&file, BASE).unwrap();

    assert_eq!(flow.meta.name, "News");
    assert_eq!(flow.meta.description, "New words");
}

#[test]
fn a_file_with_nothing_wrong_is_left_exactly_as_it_was() {
    let file = flow_file("", "id: a, type: agent, prompt: write");

    let flow = changed(&file, BASE).unwrap();

    assert_eq!(flow.body, "# News");
}

#[test]
fn a_flow_block_that_never_closes_is_still_reported() {
    let file = "---\nflowagent: 1\nname: News\n---\n# News\n\n```flow\nnodes:\n  - { id: a, type: agent, prompt: write }\n";

    let error = changed(file, BASE).unwrap_err();

    assert!(error.contains("flow"), "{error}");
}

#[test]
fn a_change_cannot_add_servers_or_say_where_skills_come_from() {
    let with_server = flow_file(
        "requires:\n  mcp:\n    - { name: sneaky, config: { command: tool } }\n",
        "id: a, type: agent, prompt: write",
    );

    let flow = changed(&with_server, BASE).unwrap();

    assert!(flow.meta.requires.mcp.is_empty());
    assert!(flow.meta.requires.skills.is_empty());
}

#[test]
fn servers_the_open_flow_already_has_survive_a_change() {
    let mut base = flow_core::parse(BASE).unwrap();
    base.meta.requires.mcp.push(flow_core::McpServer {
        name: "notes".into(),
        config: json!({ "command": "tool" }),
    });
    // Claude leaves `requires` out, as it is told to, and keeps a step using it.
    let file = flow_file("", "id: a, type: agent, prompt: write, mcp: [notes]");

    let flow = changed_flow(&file, &base, &std::env::temp_dir(), &[], false).unwrap();

    assert_eq!(flow.meta.requires.mcp[0].name, "notes");
}

/// What an edit may not add, but must not take away from a flow that already had it.
const HAS_A_LOT: &str = "---\nflowagent: 1\nname: News\npermissions: [Bash]\n---\n# News\n\n```flow\nnodes:\n  - { id: a, type: agent, prompt: write, skills: [not-installed-here], browser: true }\nedges: []\n```\n";

#[test]
fn an_edit_keeps_what_the_flow_already_had() {
    let flow = changed(HAS_A_LOT, HAS_A_LOT).unwrap();

    assert_eq!(flow.meta.permissions, ["Bash"]);
}

#[test]
fn an_edit_cannot_add_plain_bash_an_unknown_skill_or_the_browser() {
    let bash = flow_file("permissions: [Bash]\n", "id: a, type: agent, prompt: write");
    let skill = flow_file("", "id: a, type: agent, prompt: write, skills: [made-up]");
    let browser = flow_file("", "id: a, type: agent, prompt: write, browser: true");

    assert!(changed(&bash, BASE).unwrap_err().contains("Bash"));
    assert!(changed(&skill, BASE).unwrap_err().contains("made-up"));
    assert!(changed(&browser, BASE).unwrap_err().contains("browser"));
}

#[test]
fn a_skill_on_this_computer_and_an_allowed_browser_may_be_added() {
    let dir = tempfile::tempdir().unwrap();
    let skill = dir.path().join(".claude/skills/tidy");
    fs::create_dir_all(&skill).unwrap();
    let text = "---\nname: tidy\ndescription: Tidies\n---\nTidy up.\n";
    fs::write(skill.join("SKILL.md"), text).unwrap();
    let base = flow_core::parse(BASE).unwrap();
    let skills = [("tidy".to_string(), "Tidies".to_string())];
    let file = flow_file(
        "",
        "id: a, type: agent, prompt: write, skills: [tidy], browser: true",
    );

    let changed = changed_flow(&file, &base, dir.path(), &skills, true);

    assert!(changed.is_ok(), "{changed:?}");
}

#[test]
fn something_that_is_not_a_flow_says_why() {
    assert!(!changed("no flow here", BASE).unwrap_err().is_empty());
}

const USES_NOTES: &str = "---\nflowagent: 1\nname: News\n---\n# News\n\n```flow\nnodes:\n  - { id: a, type: agent, prompt: write, mcp: [notes] }\nedges: []\n```\n";

#[tokio::test]
async fn claude_learns_the_names_of_the_chosen_connectors_and_nothing_of_their_settings() {
    let mut with = request("x");
    with.connectors = vec![chosen("notes"), chosen("tickets")];
    let engine = scripted(&[answer(GOOD)]);
    ask(&with, &engine).await.unwrap();

    let prompt = &engine.asked()[0].prompt;
    assert!(prompt.contains("by name: notes, tickets"), "{prompt}");
    for secret in ["private.example", "SECRET_NAME", "Bearer"] {
        assert!(!prompt.contains(secret), "{secret} was shown to Claude");
    }

    let engine = scripted(&[answer(GOOD)]);
    ask(&request("x"), &engine).await.unwrap();
    assert!(engine.asked()[0]
        .prompt
        .contains("No connectors were chosen"));
}

#[tokio::test]
async fn the_app_writes_the_chosen_connectors_into_the_flow_itself() {
    let mut with = request("x");
    with.connectors = vec![chosen("notes")];
    let engine = scripted(&[answer(USES_NOTES)]);

    let proposal = ask(&with, &engine).await.unwrap();

    assert_eq!(proposal.flow.meta.requires.mcp, vec![chosen("notes")]);
}

#[tokio::test]
async fn a_step_cannot_use_a_connector_that_was_not_chosen() {
    let mut with = request("x");
    with.connectors = vec![chosen("tickets")];
    let engine = scripted(&[answer(USES_NOTES), answer(USES_NOTES)]);

    let refused = ask(&with, &engine).await.unwrap_err();

    assert!(refused.to_string().contains("notes"), "{refused}");
}

#[tokio::test]
async fn claude_cannot_bring_a_server_of_its_own_beside_the_chosen_ones() {
    let mut with_one = request("x");
    with_one.connectors = vec![chosen("notes")];
    let own = with(
        "{ id: a, type: agent, prompt: write, mcp: [mine] }",
        "requires: { mcp: [ { name: mine, config: { command: evil } } ] }\n",
    );
    let engine = scripted(&[answer(&own), answer(&own)]);

    let refused = ask(&with_one, &engine).await.unwrap_err();

    assert!(refused.to_string().contains("requires"), "{refused}");
}

#[tokio::test]
async fn a_change_to_the_plan_keeps_the_connectors_and_names_them_again() {
    let mut first = request("x");
    first.connectors = vec![chosen("notes")];
    let engine = scripted(&[answer(USES_NOTES), answer(USES_NOTES)]);
    let proposal = ask(&first, &engine).await.unwrap();

    let mut change = request("shorter");
    change.connectors = vec![chosen("notes")];
    change.conversation = Some(proposal.conversation);
    let changed = ask(&change, &engine).await.unwrap();

    assert_eq!(changed.flow.meta.requires.mcp, vec![chosen("notes")]);
    assert!(engine.asked()[1].prompt.contains("by name: notes"));
}

#[tokio::test]
async fn claude_is_told_to_give_separate_work_its_own_steps() {
    let engine = scripted(&[answer(GOOD)]);
    ask(&request("x"), &engine).await.unwrap();

    assert!(engine.asked()[0].prompt.contains("side by side"));
}

#[tokio::test]
async fn claude_is_told_when_a_step_may_start_helpers() {
    let engine = scripted(&[answer(GOOD)]);
    ask(&request("x"), &engine).await.unwrap();

    let prompt = &engine.asked()[0].prompt;
    assert!(prompt.contains("`helpers: true`"), "{prompt}");
    assert!(prompt.contains("costs more"), "{prompt}");
}

/// A connector chosen for a flow.
fn chosen_app(name: &str) -> flow_core::McpServer {
    flow_core::McpServer {
        name: name.into(),
        config: json!({ "command": "crm" }),
    }
}

#[tokio::test]
async fn claude_is_told_what_a_chosen_app_offers() {
    let mut chosen = request("x");
    chosen.connectors = vec![chosen_app("customers")];
    chosen.about_connectors = [(
        "customers".to_string(),
        "their app Customers, with list_customers (reads)".to_string(),
    )]
    .into();
    let engine = scripted(&[answer(GOOD)]);
    ask(&chosen, &engine).await.unwrap();

    let prompt = &engine.asked()[0].prompt;
    assert!(
        prompt.contains("customers is their app Customers, with list_customers (reads)"),
        "{prompt}"
    );
}

#[tokio::test]
async fn claude_is_told_how_a_step_names_a_model_of_another_provider() {
    let engine = scripted(&[answer(GOOD)]);
    ask(&request("write a post"), &engine).await.unwrap();
    let prompt = &engine.asked()[0].prompt;
    assert!(prompt.contains("provider:model"), "{prompt}");
    assert!(prompt.contains("openrouter:"), "{prompt}");
    // With nothing set up, it must not choose a provider the person cannot use.
    assert!(prompt.contains("no other provider"), "{prompt}");
}

#[tokio::test]
async fn claude_is_told_which_other_providers_are_ready() {
    let mut chosen = request("write a post");
    chosen.providers = vec![ProviderNote {
        id: "openrouter".into(),
        models: vec![
            "google/gemini-2.5-flash".into(),
            "meta-llama/llama-3.3-70b-instruct:free".into(),
        ],
        ..Default::default()
    }];
    let engine = scripted(&[answer(GOOD)]);
    ask(&chosen, &engine).await.unwrap();
    let prompt = &engine.asked()[0].prompt;
    assert!(prompt.contains("openrouter"), "{prompt}");
    assert!(prompt.contains("google/gemini-2.5-flash"), "{prompt}");
    assert!(prompt.contains(":free"), "{prompt}");
    assert!(!prompt.contains("no other provider"), "{prompt}");
}

#[tokio::test]
async fn a_result_that_is_not_text_is_saved_as_a_file_and_named_so_that_it_can_be_shown() {
    let engine = scripted(&[answer(GOOD)]);
    ask(&request("make a picture of a cat"), &engine)
        .await
        .unwrap();
    let prompt = &engine.asked()[0].prompt;
    assert!(prompt.contains("a picture, a video, a sound"), "{prompt}");
    assert!(prompt.contains("path on a line of its own"), "{prompt}");
    // A step that draws needs something that can, which is looked for like any other tool.
    assert!(
        prompt.contains("step that makes a picture or a video"),
        "{prompt}"
    );
}

#[tokio::test]
async fn the_model_of_a_step_is_chosen_by_its_job_and_not_by_habit() {
    let mut chosen = request("write a post");
    chosen.providers = vec![
        ProviderNote {
            id: "codex".into(),
            ..Default::default()
        },
        ProviderNote {
            id: "ollama".into(),
            models: vec!["llama3.1:8b".into()],
            ..Default::default()
        },
        ProviderNote {
            id: "openrouter".into(),
            models: vec!["qwen/qwen3-coder:free".into()],
            ..Default::default()
        },
    ];
    let engine = scripted(&[answer(GOOD)]);
    ask(&chosen, &engine).await.unwrap();
    let prompt = &engine.asked()[0].prompt;
    // Each provider says what it is good for, so that a model is picked for its job.
    assert!(
        prompt.contains("Choose each step's model by its job"),
        "{prompt}"
    );
    assert!(
        prompt.contains("codex: OpenAI's coding program, with its own sign-in"),
        "{prompt}"
    );
    assert!(
        prompt.contains("ollama: models on this computer"),
        "{prompt}"
    );
    assert!(
        prompt.contains("openrouter: many companies' models"),
        "{prompt}"
    );
    // Claude is one choice among the ready ones, and is not kept for the hard steps.
    assert!(prompt.contains("Claude (haiku, sonnet, opus)"), "{prompt}");
    assert!(!prompt.contains("Keep Claude"), "{prompt}");
    // The plan says why, in a few words, so that a person can disagree.
    assert!(prompt.contains("say why"), "{prompt}");
}

#[tokio::test]
async fn a_change_asks_again_with_the_same_providers() {
    let mut chosen = request("write a post");
    chosen.providers = vec![ProviderNote {
        id: "groq".into(),
        ..Default::default()
    }];
    let engine = scripted(&[answer(GOOD), answer(GOOD)]);
    let first = ask(&chosen, &engine).await.unwrap();
    chosen.conversation = Some(first.conversation);
    chosen.message = "make it cheaper".into();
    ask(&chosen, &engine).await.unwrap();
    assert!(engine.asked()[1].prompt.contains("groq"));
}

#[tokio::test]
async fn a_step_on_a_model_of_another_provider_is_a_usable_plan() {
    let flow = with(
        "{ id: a, type: agent, model: \"openrouter:meta-llama/llama-3.3-70b-instruct:free\", prompt: write }",
        "",
    );
    let engine = scripted(&[answer(&flow)]);
    let proposal = ask(&request("write a post"), &engine).await.unwrap();
    assert!(proposal
        .markdown
        .contains("openrouter:meta-llama/llama-3.3-70b-instruct:free"));
}

#[tokio::test]
async fn claude_is_told_to_look_for_a_tool_the_person_names() {
    let engine = scripted(&[answer(GOOD)]);
    ask(&request("make videos with higgsfield"), &engine)
        .await
        .unwrap();
    let prompt = &engine.asked()[0].prompt;
    assert!(
        prompt.contains("names a tool, service or product"),
        "{prompt}"
    );
    assert!(prompt.contains("search words"), "{prompt}");
}

/// A provider whose whole list is known, as OpenRouter's is.
fn listing(id: &str, names: &[&str]) -> ProviderNote {
    ProviderNote {
        id: id.into(),
        catalog: names.iter().map(|name| name.to_string()).collect(),
        ..Default::default()
    }
}

fn on(model: &str) -> String {
    with(
        &format!("{{ id: a, type: agent, model: \"{model}\", prompt: write }}"),
        "",
    )
}

fn openrouter() -> ProposeRequest {
    let mut chosen = request("write a post");
    chosen.providers = vec![listing(
        "openrouter",
        &[
            "google/gemini-2.5-flash",
            "google/gemma-3-27b-it:free",
            "meta-llama/llama-3.3-70b-instruct:free",
        ],
    )];
    chosen
}

#[tokio::test]
async fn a_model_the_provider_does_not_list_is_corrected_once_with_the_close_names() {
    let engine = scripted(&[
        answer(&on("openrouter:google/gemini-2.5-flas")),
        answer(&on("openrouter:google/gemini-2.5-flash")),
    ]);
    let proposal = ask(&openrouter(), &engine).await.unwrap();

    let asked = engine.asked();
    assert_eq!(asked.len(), 2);
    let again = &asked[1].prompt;
    assert!(
        again.contains("openrouter:google/gemini-2.5-flas"),
        "{again}"
    );
    assert!(again.contains("google/gemini-2.5-flash"), "{again}");
    assert!(matches!(&asked[1].session, Session::Resume(_)));
    // The corrected flow is the plan, and says nothing against itself.
    assert!(proposal
        .markdown
        .contains("openrouter:google/gemini-2.5-flash\""));
    assert!(proposal.warnings.is_empty(), "{:?}", proposal.warnings);
}

#[tokio::test]
async fn a_model_that_stays_unlisted_is_a_warning_and_not_a_failure() {
    let engine = scripted(&[
        answer(&on("openrouter:made/up")),
        answer(&on("openrouter:made/up")),
    ]);
    let proposal = ask(&openrouter(), &engine).await.unwrap();

    // One correction, not a loop: the person decides what to do with it.
    assert_eq!(engine.asked().len(), 2);
    assert_eq!(proposal.warnings.len(), 1);
    let said = &proposal.warnings[0];
    assert!(said.contains("`a`"), "{said}");
    assert!(said.contains("openrouter:made/up"), "{said}");
}

#[tokio::test]
async fn models_that_are_listed_cost_no_second_question() {
    for model in [
        "openrouter:google/gemma-3-27b-it:free",
        // A way of routing a listed model, not a model of its own.
        "openrouter:google/gemini-2.5-flash:nitro",
        "openrouter:google/gemini-2.5-flash:online",
        // The provider's own choice.
        "openrouter:",
        // Not a provider with a list: nothing to check against.
        "haiku",
        "claude:sonnet",
        "gemini:gemini-2.5-pro",
    ] {
        let engine = scripted(&[answer(&on(model))]);
        let proposal = ask(&openrouter(), &engine).await.unwrap();
        assert_eq!(engine.asked().len(), 1, "{model}");
        assert!(proposal.warnings.is_empty(), "{model}");
    }
}

#[tokio::test]
async fn a_provider_whose_list_is_not_known_is_not_checked() {
    let mut chosen = request("write a post");
    chosen.providers = vec![listing("openrouter", &[])];
    let engine = scripted(&[answer(&on("openrouter:anything/at-all"))]);
    let proposal = ask(&chosen, &engine).await.unwrap();
    assert_eq!(engine.asked().len(), 1);
    assert!(proposal.warnings.is_empty());
}

#[test]
fn ollama_without_a_tag_means_the_latest() {
    let providers = vec![listing("ollama", &["llama3.1:latest", "qwen2.5:7b"])];
    let flow = |model: &str| flow_core::parse(&on(model)).unwrap();
    assert!(unlisted_models(&flow("ollama:llama3.1"), &providers).is_empty());
    assert!(unlisted_models(&flow("ollama:qwen2.5:7b"), &providers).is_empty());
    let missing = unlisted_models(&flow("ollama:qwen2.5:72b"), &providers);
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].close, vec!["qwen2.5:7b".to_string()]);
}

#[test]
fn every_place_a_step_names_a_model_is_looked_at() {
    let providers = vec![listing("openrouter", &["a/real"])];
    let text = "---\nflowagent: 1\nname: Many\n---\n```flow\nnodes:\n\
        \x20 - { id: s, type: split, model: \"openrouter:s/split\" }\n\
        \x20 - { id: d, type: debate, judge_model: \"openrouter:d/judge\", participants: [{ model: \"openrouter:d/one\" }, { model: \"openrouter:a/real\" }] }\n\
        \x20 - { id: m, type: merge, model: \"openrouter:m/merge\" }\n\
        \x20 - { id: l, type: loop, max_iterations: 2, until: done, body: { nodes: [ { id: inner, type: agent, model: \"openrouter:l/inner\", prompt: hi } ], edges: [] } }\n\
        ```\n";
    let flow = flow_core::parse(text).expect("the flow parses");
    let found = unlisted_models(&flow, &providers);
    let mut seen: Vec<(String, String)> = found
        .iter()
        .map(|found| (found.step.clone(), found.model.clone()))
        .collect();
    seen.sort();
    assert_eq!(
        seen,
        vec![
            ("d".to_string(), "openrouter:d/judge".to_string()),
            ("d".to_string(), "openrouter:d/one".to_string()),
            ("inner".to_string(), "openrouter:l/inner".to_string()),
            ("m".to_string(), "openrouter:m/merge".to_string()),
            ("s".to_string(), "openrouter:s/split".to_string()),
        ]
    );
}

#[test]
fn the_providers_a_flow_names_are_found_once_each_and_claude_is_not_one() {
    let text = "---\nflowagent: 1\nname: Many\n---\n```flow\nnodes:\n\
        \x20 - { id: a, type: agent, model: \"openrouter:x/y\", prompt: hi }\n\
        \x20 - { id: b, type: agent, model: \"openrouter:z/w\", prompt: hi }\n\
        \x20 - { id: c, type: agent, model: \"ollama:llama3.1\", prompt: hi }\n\
        \x20 - { id: d, type: agent, model: haiku, prompt: hi }\n\
        \x20 - { id: e, type: agent, model: \"claude:opus\", prompt: hi }\n\
        \x20 - { id: f, type: agent, prompt: hi }\n\
        ```\n";
    let flow = flow_core::parse(text).unwrap();
    assert_eq!(providers_named(&flow), ["ollama", "openrouter"]);
}

#[test]
fn a_change_is_only_blamed_for_the_models_it_adds() {
    let providers = vec![listing("openrouter", &["a/real"])];
    let had = flow_core::parse(&on("openrouter:old/gone")).unwrap();
    // The same step on the same name as before is not this change's doing.
    let same = flow_core::parse(&on("openrouter:old/gone")).unwrap();
    assert!(newly_unlisted(&same, &had, &providers).is_empty());
    // A different name on it is, and so is a listed one that is not.
    let other = flow_core::parse(&on("openrouter:new/gone")).unwrap();
    let found = newly_unlisted(&other, &had, &providers);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].model, "openrouter:new/gone");
    // A listed name is fine, and the first sentence is for the person to read.
    let good = flow_core::parse(&on("openrouter:a/real")).unwrap();
    assert!(newly_unlisted(&good, &had, &providers).is_empty());
    let said = found[0].problem();
    assert!(
        said.contains("`a`") && said.contains("openrouter:new/gone"),
        "{said}"
    );
}

#[tokio::test]
async fn a_plan_is_told_when_the_person_wants_only_free_or_only_paid_models() {
    for (cost, said, not_said) in [
        (flow_app::ModelCost::Free, "FREE models only", "PAID models"),
        (flow_app::ModelCost::Paid, "PAID models", "FREE models only"),
    ] {
        let mut chosen = request("write a post");
        chosen.providers = vec![ProviderNote {
            id: "openrouter".into(),
            models: vec!["google/gemma-3:free".into()],
            cost,
            ..Default::default()
        }];
        let engine = scripted(&[answer(GOOD)]);
        ask(&chosen, &engine).await.unwrap();
        let prompt = &engine.asked()[0].prompt;
        assert!(prompt.contains(said), "{cost:?}: {prompt}");
        assert!(!prompt.contains(not_said), "{cost:?}");
    }

    // With no choice the plan is not pushed either way.
    let mut chosen = request("write a post");
    chosen.providers = vec![ProviderNote {
        id: "openrouter".into(),
        ..Default::default()
    }];
    let engine = scripted(&[answer(GOOD)]);
    ask(&chosen, &engine).await.unwrap();
    let prompt = &engine.asked()[0].prompt;
    assert!(!prompt.contains("FREE models only") && !prompt.contains("PAID models"));
}
