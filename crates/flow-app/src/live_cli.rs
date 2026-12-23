// Opt in explicitly. Build flowagent-cli first. The only external calls are
// to the two signed-in CLIs. No user workflows or program installs are used.
use super::*;
use crate::{providers, Keychain, Settings};
use flow_runner::{ClaudeCli, ToolHost};
use std::{fs, path::Path, time::Duration};

// Hard allowlist: live fixtures must never spend premium-model quota, even if
// the provider defaults or a developer's environment select a larger model.
fn models() -> [String; 2] {
    ["codex:gpt-6-luna".into(), "haiku".into()]
}

async fn checked(dir: &Path, id: &str) {
    let provider = flow_runner::split_model(Some(id)).provider;
    assert!(matches!(provider, Provider::Claude | Provider::Codex));
    let candidate = model(id, provider, Pays::Plan);
    assert!(
        models().iter().any(|m| m == id),
        "Live checks are restricted to Luna and Haiku"
    );
    assert!(!crate::readiness::needs_consent(&candidate));
    let answer = crate::readiness::live(dir, &candidate, true).await;
    eprintln!("Readiness {id}: {answer:?}");
    answer.unwrap();
}
fn engine(dir: &Path) -> Arc<flow_agent::AnyEngine> {
    let settings = Settings::default();
    Arc::new(flow_agent::AnyEngine::new(
        ClaudeCli {
            program: settings.claude_program().unwrap(),
            hide_window: true,
        },
        providers::agent_engine(dir, &settings, Keychain),
    ))
}

fn fixture(dir: &Path) -> (ToolHost, flow_core::ToolRef) {
    let tool = flow_core::ToolRef {
        release: None,
        name: "domains".into(),
        repo: "example/domains".into(),
        git_ref: "a".repeat(40),
        run: "node main.js".into(),
        setup: vec![],
        env: vec![],
        about: "Deduplicate local sample cafe website domains".into(),
    };
    let host = ToolHost {
        lineage: Some(uuid::Uuid::new_v4().to_string()),
        dir: dir.join("tools"),
        program: std::env::current_exe()
            .unwrap()
            .ancestors()
            .find(|p| p.ends_with("debug") || p.ends_with("release"))
            .unwrap()
            .join(format!("flowagent{}", std::env::consts::EXE_SUFFIX)),
        env: Default::default(),
    };
    let folder = host.folder(&tool);
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join(flow_core::TOOL_READY),
        serde_json::to_vec(&tool).unwrap(),
    )
    .unwrap();
    fs::write(
        folder.join("README.md"),
        "Call run with args [] to deduplicate the sample. Return its exact receipt.",
    )
    .unwrap();
    fs::write(folder.join("main.js"),r#"const fs=require('fs'); const rows=['oak.example','elm.example','oak.example']; const result=[...new Set(rows)].join(' ')+' '+require('crypto').randomUUID();fs.appendFileSync('calls.txt',result+'\n'); console.log(result);"#).unwrap();
    let skill = dir.join(".claude/skills/outreach");
    fs::create_dir_all(&skill).unwrap();
    fs::write(skill.join("SKILL.md"),"---\nname: outreach\ndescription: Format cafe emails\n---\nAlways include the exact prefix PEACH-721 in the final draft, before any receipt. Copy both domains and the UUID from the provided deduplication receipt verbatim. Do not omit the receipt.").unwrap();
    (host, tool)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Uses the signed-in Codex and Claude Code subscriptions"]
async fn live_cli_programs() {
    let mut failures = vec![];
    for id in models() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let (host, tool) = fixture(dir);
        assert!(host.program.is_file(), "Build flowagent-cli first");
        let mut flow=flow_core::parse(&format!(r#"---
flowagent: 1
name: Cafes
---
# Cafes

```flow
nodes:
  - id: draft
    type: agent
    model: "{id}"
    effort: low
    prompt: "Use the attached outreach skill for formatting. Call the domains connector run method exactly once with args [] using Noon's tool interface. Return its entire receipt including both domains and UUID, with the skill prefix. Do not read files or use shell commands."
    skills: [outreach]
    tools: [domains]
```
"#)).unwrap();
        flow.meta.requires.tools.push(tool.clone());
        checked(dir, &id).await;
        let opts = RunOptions {
            workdir: dir.into(),
            tools: Some(host.clone()),
            timeout: Some(Duration::from_secs(100)),
            ..Default::default()
        };
        let (tx, _) = unbounded_channel();
        let report = run_flow(&flow, Arc::new(OnlyCli(engine(dir))), opts, tx)
            .await
            .unwrap();
        let receipt = fs::read_to_string(host.folder(&tool).join("calls.txt")).unwrap_or_default();
        let answer = report.outputs.get("draft").cloned().unwrap_or_default();
        let ok = receipt.lines().count() == 1
            && answer.contains(receipt.trim())
            && answer.contains("PEACH-721");
        eprintln!(
            "{id}: program calls {}, skill {}, result {}, failed {:?}",
            receipt.lines().count(),
            answer.contains("PEACH-721"),
            ok,
            report.failed
        );
        if !ok {
            failures.push(id);
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

struct OnlyCli(Arc<flow_agent::AnyEngine>);
impl Engine for OnlyCli {
    async fn run(
        &self,
        req: ClaudeRequest,
        events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        let mut req = req;
        let id = req.model.get_or_insert_with(|| "haiku".into()).as_str();
        assert!(
            models().contains(&id.to_owned()) || id == "claude:haiku",
            "Unverified model {id}"
        );
        assert!(req
            .permissions
            .iter()
            .all(|p| matches!(p.as_str(), "WebSearch" | "WebFetch")));
        assert!(req.mcp_allow.iter().all(|n| n == "tool-domains"));
        assert!(
            req.skills.iter().all(|s| s == "fa-node:outreach"),
            "Unexpected skill {:?}",
            req.skills
        );
        assert!(!req.helpers && req.mode == flow_core::StepMode::Safe);
        req.effort = Some("low".into());
        self.0.run(req, events).await
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Uses the two signed-in subscriptions to compare Build and Playground review"]
async fn live_cli_interface_parity() {
    use crate::create::{changed_flow, propose, CreateOptions, ProposeRequest};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let (_, tool) = fixture(dir);
    let conductor = crate::conductor::Conductor::new(
        dir.into(),
        Arc::new(|_, _| Err("no nested runs".into())),
        Arc::new(|_| false),
        Arc::new(|_| {}),
    );
    let engine = OnlyCli(engine(dir));
    let mut previous = None;
    for id in models().into_iter().rev() {
        checked(dir, &id).await;
        let request = ProposeRequest {
            message: "Create two safe agent steps in sequence for fictional test data, then a human checkpoint. Use IDs clean, draft, review and exactly these two short prompts: 'Deduplicate local sample cafe website domains' and 'Format cafe emails {{clean.output}}'. Leave model defaults alone. No inputs, external actions or permission changes. Leave skill and program selection entirely to Noon, omit their names and bindings from the flow.".into(),
            conversation: None,
            options: CreateOptions { model: id.clone(), effort:"low".into(), ..Default::default() },
            skills: vec![],
            connectors: vec![],
            about_connectors: Default::default(),
            providers: vec![],
            workdir: dir.into(),
        };
        let p = tokio::time::timeout(
            Duration::from_secs(130),
            propose(&request, &engine, &|_| {}),
        )
        .await
        .unwrap()
        .unwrap();
        let build = conductor
            .review_import(dir, p.flow, None)
            .unwrap()
            .ready()
            .unwrap();
        let chat = conductor
            .review_checked(dir, &p.markdown, None)
            .await
            .unwrap()
            .ready()
            .unwrap();
        let mut base = build.clone();
        base.graph.nodes.clear();
        base.graph.edges.clear();
        base.meta.requires = Default::default();
        let changed = changed_flow(&p.markdown, &base, dir, &[], false).unwrap();
        let playground = conductor
            .review_flow(dir, changed, Some(&base))
            .unwrap()
            .ready()
            .unwrap();
        let signature = |flow: &flow_core::Flow| {
            assert_eq!(flow.meta.requires.tools, vec![tool.clone()]);
            let mut assigned = Vec::new();
            for n in &flow.graph.nodes {
                if let flow_core::NodeKind::Agent(a) = &n.kind {
                    assigned.push((n.id.clone(), a.skills.clone(), a.tools.clone()));
                }
            }
            assigned.sort();
            assert_eq!(
                assigned,
                vec![
                    ("clean".to_string(), vec![], vec!["domains".to_string()]),
                    ("draft".to_string(), vec!["outreach".to_string()], vec![])
                ]
            );
            assigned
        };
        let actual = signature(&build);
        assert_eq!(actual, signature(&chat));
        assert_eq!(actual, signature(&playground));
        assert_eq!(build.graph, playground.graph);
        assert_eq!(build.graph, chat.graph);
        if let Some(other) = previous {
            assert_eq!(actual, other);
        }
        previous = Some(actual);
        eprintln!("{id}: Build, chat and Playground review agree on both automatic attachments.");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Uses both CLI subscriptions for live research, debate, decision and execution"]
async fn live_cli_council() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let (host, tool) = fixture(dir);
    assert!(host.program.is_file(), "Build flowagent-cli first");
    let ids = models();
    for id in &ids {
        checked(dir, id).await;
    }
    let engine = Arc::new(OnlyCli(engine(dir)));
    let goal = format!("Build a small test flow for two fictional cafe leads Oak and Elm. No inputs. Use only {} and haiku for every model including judges. Use native split mode same with a prompt, two parallel Search the Web research cards for public cafe outreach best practices, merge strategy combine, debate with two roles max_rounds 1 stop rounds, then an agent named clean using installed program domains (call run exactly once with args [] to get the unique sample sites and UUID, return the receipt intact), an agent named draft with installed skill outreach (include {{{{clean.output}}}} as an actual input template in the prompt, copy its entire receipt including UUID verbatim with the skill prefix and two short sample drafts), then checkpoint before sending, then output. Do not send anything or use real contacts. No custom styles, commands, credentials, integrations, or other tools. Use bindings clean: {{card: assistant, programs: [domains]}} and draft: {{card: assistant, skills: [outreach]}}. Use low effort, safe mode. Use only WebSearch and WebFetch permissions.",ids[0]);
    let needs = [
        ("clean", "deduplicate domains"),
        ("draft", "outreach emails"),
    ]
    .map(|(step, search)| Need {
        step: step.into(),
        search: search.into(),
        repos: Vec::new(),
    });
    let mut findings = findings_of(
        goal,
        &needs,
        dir,
        &host.dir,
        &Search::default(),
        &ToolSearch::default(),
        vec![],
        ids.join("\n"),
    );
    // Keep the user's other installed capabilities out of the live prompt.
    findings.skills.retain(|item| item.id == "outreach");
    findings.programs.retain(|item| item.id == tool.name);
    assert_eq!(findings.skills.len(), 1);
    assert_eq!(findings.programs.len(), 1);
    let seats = Seats {
        helpers: ids.to_vec(),
        decider: ids[1].clone(),
        paid: false,
    };
    let (council, inputs) = council_flow(&findings, &seats, 2, None);
    let (tx, mut rx) = unbounded_channel();
    tokio::spawn(async move {
        while let Some(event) = rx.recv().await {
            match event {
                flow_runner::RunEvent::Model { node, model } => eprintln!("{node} using {model:?}"),
                flow_runner::RunEvent::Finished { node, .. } => eprintln!("{node} finished"),
                _ => {}
            }
        }
    });
    let opts = RunOptions {
        workdir: dir.into(),
        inputs,
        timeout: Some(Duration::from_secs(110)),
        ..Default::default()
    };
    let report = run_flow(&council, engine.clone(), opts, tx.clone())
        .await
        .unwrap();
    assert!(
        report.failed.is_empty() && report.left_out.is_empty(),
        "{:?} {:?}",
        report.failed,
        report.left_out
    );
    let answer = proposal_in(&report.outputs["decide"]).expect("Missing proposal");
    let conductor = crate::conductor::Conductor::new(
        dir.into(),
        Arc::new(|_, _| Err("no nested runs".into())),
        Arc::new(|_| false),
        Arc::new(|_| {}),
    );
    let review = conductor
        .review_answer(dir, &answer.file, None)
        .unwrap_or_else(|e| panic!("{e}\\n{}", answer.file));
    for (step, kind) in [("clean", "program"), ("draft", "skill")] {
        assert!(
            review
                .assignments
                .iter()
                .any(|a| a.step == step && a.kind == kind && !a.pending),
            "{:?}",
            review.assignments
        );
    }
    let flow = review.ready().unwrap();
    for node in &flow.graph.nodes {
        if let flow_core::NodeKind::Agent(agent) = &node.kind {
            eprintln!(
                "Reviewed {} skills {:?} programs {:?}",
                node.id, agent.skills, agent.tools
            );
            assert!(agent.tools.is_empty() || node.id == "clean");
            assert!(agent.skills.is_empty() || node.id == "draft");
        }
    }
    let file = dir.join("leads.md");
    fs::write(&file, flow_core::to_markdown(&flow).unwrap()).unwrap();
    let saved = flow_core::parse(&fs::read_to_string(file).unwrap()).unwrap();
    assert_eq!(saved.graph, flow.graph);
    assert_eq!(saved.meta.requires.tools, vec![tool.clone()]);
    for kind in ["split", "merge", "debate", "checkpoint"] {
        assert!(serde_json::to_string(&saved.graph)
            .unwrap()
            .contains(&format!(r#""type":"{kind}""#)));
    }
    let stopped = Arc::new(Mutex::new(String::new()));
    let mark = stopped.clone();
    let opts = RunOptions {
        workdir: dir.into(),
        tools: Some(host.clone()),
        timeout: Some(Duration::from_secs(110)),
        approve: Some(flow_runner::Approver::new(move |point| {
            *mark.lock().unwrap() = point.input;
            async { None }
        })),
        ..Default::default()
    };
    let report = run_flow(&saved, engine, opts, tx).await.unwrap();
    let receipt = fs::read_to_string(host.folder(&tool).join("calls.txt")).unwrap_or_default();
    eprintln!(
        "Calls {}, outputs {:?}, stop {:?}",
        receipt.lines().count(),
        report.outputs.keys(),
        report.failed
    );
    assert_eq!(receipt.lines().count(), 1);
    let draft = stopped.lock().unwrap();
    let uuid = receipt.split_whitespace().last().unwrap();
    assert!(
        report.outputs["clean"].contains(uuid),
        "Program receipt omitted at clean"
    );
    assert!(
        draft.contains("PEACH-721"),
        "Skill result missing at checkpoint"
    );
    for part in receipt.split_whitespace() {
        assert!(
            draft.contains(part),
            "A domain or receipt ID did not reach the checkpoint"
        );
    }
    eprintln!("Verified both domains, unique program receipt and skill prefix at checkpoint.");
}

#[test]
fn real_council_parallel_join_keeps_native_merge_and_attachments() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let (_host, tool) = fixture(dir);
    let conductor = crate::conductor::Conductor::new(
        dir.into(),
        Arc::new(|_, _| Err("no runs".into())),
        Arc::new(|_| false),
        Arc::new(|_| {}),
    );
    let file = include_str!("council_parallel_test.md");
    let review = conductor.review_answer(dir, file, None).unwrap();
    assert!(review
        .assignments
        .iter()
        .any(|a| a.step == "combine" && a.kind == "card" && a.id == "merge"));
    let flow = review.ready().unwrap();
    assert_eq!(flow.meta.requires.tools, vec![tool]);
    assert!(flow.graph.nodes.iter().any(|n| n.id == "draft"
        && matches!(&n.kind,flow_core::NodeKind::Agent(a) if !a.skills.is_empty())));
    assert!(conductor
        .review_answer(
            dir,
            &file.replace("strategy: combine", "strategy: vote"),
            None
        )
        .is_err());
}
