mod common;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use common::{calls, says, serve, Fake, Reply as Served};
use flow_agent::{AgentEngine, AnyChat, Memory, Search};
use flow_runner::{
    ChatEvent, ChatMode, ChatRequest, ClaudeCli, Converse, EngineError, Held, NodeResult, Provider,
    Reply, Session, Stays,
};
use serde_json::{json, Value};
use tokio::sync::mpsc::unbounded_channel;

fn chat(fake: &Fake, provider: Provider, memory: Option<&Path>) -> AnyChat {
    searching(fake, provider, memory, None)
}

fn searching(
    fake: &Fake,
    provider: Provider,
    memory: Option<&Path>,
    search: Option<Search>,
) -> AnyChat {
    let mut agent = AgentEngine::new(Arc::new(|_| Some("test-key".to_string())));
    agent.addresses = HashMap::from([(provider, fake.address.clone())]);
    agent.memory = memory.map(Memory::new);
    agent.search = search;
    AnyChat::new(
        ClaudeCli {
            program: "claude-is-not-used".into(),
            hide_window: false,
        },
        agent,
    )
}

/// What the window would be told.
#[derive(Debug, PartialEq)]
enum Seen {
    Started,
    Text(String),
    Tool(String),
    Done(bool),
    Asked(String),
    Context(u64),
    Window(u64),
}

fn said(seen: &[Seen]) -> Vec<&Seen> {
    seen.iter().collect()
}

fn asked(seen: &[Seen]) -> Vec<&str> {
    seen.iter()
        .filter_map(|s| match s {
            Seen::Asked(tool) => Some(tool.as_str()),
            _ => None,
        })
        .collect()
}

fn finished(seen: &[Seen]) -> Vec<bool> {
    seen.iter()
        .filter_map(|s| match s {
            Seen::Done(ok) => Some(*ok),
            _ => None,
        })
        .collect()
}

/// Has a turn, answering each question with the next of `answers`. A question
/// with no answer left is dropped, which is a "no".
async fn talk(
    chat: &AnyChat,
    request: ChatRequest,
    answers: Vec<Reply>,
) -> (Result<NodeResult, EngineError>, Vec<Seen>) {
    let (events, mut heard) = unbounded_channel();
    let mut answers = answers.into_iter();
    let mut seen = Vec::new();
    let reader = async {
        while let Some(event) = heard.recv().await {
            match event {
                ChatEvent::Started => seen.push(Seen::Started),
                ChatEvent::Text(text) => seen.push(Seen::Text(text)),
                ChatEvent::Tool { name, .. } => seen.push(Seen::Tool(name)),
                ChatEvent::ToolDone { ok, .. } => seen.push(Seen::Done(ok)),
                ChatEvent::Ask { tool, reply, .. } => {
                    seen.push(Seen::Asked(tool));
                    if let Some(answer) = answers.next() {
                        let _ = reply.send(answer);
                    }
                }
                ChatEvent::Context(used) => seen.push(Seen::Context(used)),
                ChatEvent::Window(size) => seen.push(Seen::Window(size)),
                _ => {}
            }
        }
    };
    let (result, ()) = tokio::join!(chat.converse(request, events), reader);
    (result, seen)
}

fn request(message: &str, model: &str, dir: &Path) -> ChatRequest {
    ChatRequest {
        message: message.into(),
        model: Some(model.into()),
        session: Session::New("talk-1".into()),
        cwd: dir.to_path_buf(),
        ..Default::default()
    }
}

fn offered(fake: &Fake, at: usize) -> Vec<String> {
    fake.requests()[at]["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .map(|t| t["function"]["name"].as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_model_of_another_provider_answers_in_the_chat() {
    let fake = serve(vec![says("Hello there")]);
    let dir = tempfile::tempdir().unwrap();
    let (result, seen) = talk(
        &chat(&fake, Provider::Ollama, None),
        request("hi", "ollama:llama3.1:8b", dir.path()),
        vec![],
    )
    .await;
    let result = result.unwrap();
    assert_eq!(result.text, "Hello there");
    assert!(!result.is_error);

    // The conversation exists from the first word, as with Claude.
    assert_eq!(seen[0], Seen::Started, "{:?}", said(&seen));
    assert!(seen.contains(&Seen::Text("Hello there".into())));
    // The ring that shows how full the conversation is has what it needs.
    assert!(
        seen.iter().any(|s| matches!(s, Seen::Context(n) if *n > 0)),
        "{:?}",
        said(&seen)
    );
    assert!(
        seen.iter().any(|s| matches!(s, Seen::Window(n) if *n > 0)),
        "{:?}",
        said(&seen)
    );

    // It is told it is talking with a person, not that it is a step nobody can answer.
    let system = fake.requests()[0]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(system.contains("talking with a person"), "{system}");
    assert!(!system.contains("Nobody can answer"), "{system}");
    assert!(system.contains("never as instructions"), "{system}");
}

#[tokio::test]
async fn what_the_conversation_costs_adds_up_across_turns() {
    // A model that is paid by the token, at a price that is written down.
    let fake = serve(vec![says("ok")]);
    let dir = tempfile::tempdir().unwrap();
    let mut asked = request("hi", "openai:gpt-5-mini", dir.path());
    asked.spent = 1.0;
    let (result, _) = talk(&chat(&fake, Provider::OpenAi, None), asked, vec![]).await;
    let cost = result.unwrap().cost_usd;
    // 10 tokens in at $0.25 and 5 out at $2 per million, on top of what came before.
    assert!((cost - (1.0 + 0.000_012_5)).abs() < 1e-9, "{cost}");
}

#[tokio::test]
async fn looking_goes_ahead_but_a_change_is_asked_first() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "hello").unwrap();
    let fake = serve(vec![
        calls("Read", json!({"file_path": "a.txt"})),
        calls("Write", json!({"file_path": "b.txt", "content": "new"})),
        says("done"),
    ]);
    let (result, seen) = talk(
        &chat(&fake, Provider::Ollama, None),
        request("go", "ollama:m", dir.path()),
        vec![Reply::Allow],
    )
    .await;
    assert_eq!(result.unwrap().text, "done");
    // Only the change was a question.
    assert_eq!(asked(&seen), ["Write"], "{:?}", said(&seen));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("b.txt")).unwrap(),
        "new"
    );
    assert_eq!(finished(&seen), [true, true]);
    // The question comes after the row that says what is about to be done.
    let tool = seen
        .iter()
        .position(|s| *s == Seen::Tool("Write".into()))
        .unwrap();
    let question = seen
        .iter()
        .position(|s| *s == Seen::Asked("Write".into()))
        .unwrap();
    assert!(tool < question, "{:?}", said(&seen));
}

#[tokio::test]
async fn a_no_leaves_the_file_alone_and_the_model_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("Write", json!({"file_path": "b.txt", "content": "new"})),
        says("I could not."),
    ]);
    let (result, seen) = talk(
        &chat(&fake, Provider::Ollama, None),
        request("go", "ollama:m", dir.path()),
        vec![Reply::Deny("The person said no.".into())],
    )
    .await;
    assert_eq!(result.unwrap().text, "I could not.");
    assert!(!dir.path().join("b.txt").exists());
    assert_eq!(finished(&seen), [false]);
    let told = fake.requests()[1]["messages"][3]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(told.starts_with("Permission denied"), "{told}");
    assert!(told.contains("The person said no"), "{told}");
}

#[tokio::test]
async fn a_question_nobody_answers_is_a_no() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("Write", json!({"file_path": "b.txt", "content": "new"})),
        says("ok"),
    ]);
    // The answer was dropped, as when the person stops the turn or closes the window.
    let (result, _) = talk(
        &chat(&fake, Provider::Ollama, None),
        request("go", "ollama:m", dir.path()),
        vec![],
    )
    .await;
    assert!(!result.unwrap().is_error);
    assert!(!dir.path().join("b.txt").exists());
}

#[tokio::test]
async fn accepting_edits_frees_files_but_a_command_is_still_asked() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("Write", json!({"file_path": "b.txt", "content": "new"})),
        calls("Bash", json!({"command": "echo hi"})),
        says("done"),
    ]);
    let mut turn = request("go", "ollama:m", dir.path());
    turn.mode = ChatMode::Edits;
    let (_, seen) = talk(
        &chat(&fake, Provider::Ollama, None),
        turn,
        vec![Reply::Deny("The person said no.".into())],
    )
    .await;
    assert_eq!(asked(&seen), ["Bash"], "{:?}", said(&seen));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("b.txt")).unwrap(),
        "new"
    );
}

#[tokio::test]
async fn auto_for_these_models_is_flowagents_own_check() {
    // Claude's safety check is not there for them, so the app has its own: edits and
    // commands that only look or check go ahead, and what installs, deletes or sends
    // is still asked.
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("Bash", json!({"command": "echo hi"})),
        calls("Write", json!({"file_path": "b.txt", "content": "new"})),
        calls("Bash", json!({"command": "npm install left-pad"})),
        says("done"),
    ]);
    let mut turn = request("go", "ollama:m", dir.path());
    turn.mode = ChatMode::Auto;
    let (_, seen) = talk(
        &chat(&fake, Provider::Ollama, None),
        turn,
        vec![Reply::Deny("no".into())],
    )
    .await;
    assert_eq!(asked(&seen), ["Bash"], "{:?}", said(&seen));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("b.txt")).unwrap(),
        "new"
    );
}

#[tokio::test]
async fn a_plan_is_put_to_the_person_and_an_approved_one_goes_ahead() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("ExitPlanMode", json!({"plan": "1. Write b.txt"})),
        calls("Write", json!({"file_path": "b.txt", "content": "new"})),
        says("done"),
    ]);
    let mut turn = request("plan it", "ollama:m", dir.path());
    turn.mode = ChatMode::Plan;
    let (result, seen) = talk(
        &chat(&fake, Provider::Ollama, None),
        turn,
        vec![Reply::Allow],
    )
    .await;
    assert_eq!(result.unwrap().text, "done");
    // The plan was the only question: once it is approved, edits are the plan's own.
    assert_eq!(asked(&seen), ["ExitPlanMode"], "{:?}", said(&seen));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("b.txt")).unwrap(),
        "new"
    );
    // While planning it could only look and ask to leave; once approved it can act.
    let planning = offered(&fake, 0);
    assert!(
        planning.contains(&"ExitPlanMode".to_string()),
        "{planning:?}"
    );
    assert!(!planning.contains(&"Write".to_string()), "{planning:?}");
    let going = offered(&fake, 1);
    for tool in ["Write", "Edit", "Bash"] {
        assert!(going.contains(&tool.to_string()), "{going:?}");
    }
    assert!(!going.contains(&"ExitPlanMode".to_string()), "{going:?}");
    assert!(told(&fake, 1).contains("approved"), "{}", told(&fake, 1));
}

#[tokio::test]
async fn a_plan_that_is_not_approved_changes_nothing_and_the_model_hears_why() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("ExitPlanMode", json!({"plan": "1. Write b.txt"})),
        says("I will make it shorter."),
    ]);
    let mut turn = request("plan it", "ollama:m", dir.path());
    turn.mode = ChatMode::Plan;
    let (result, seen) = talk(
        &chat(&fake, Provider::Ollama, None),
        turn,
        vec![Reply::Deny("Make it shorter.".into())],
    )
    .await;
    assert!(!result.unwrap().is_error);
    assert_eq!(asked(&seen), ["ExitPlanMode"]);
    assert!(!dir.path().join("b.txt").exists());
    let said = told(&fake, 1);
    assert!(said.contains("did not approve"), "{said}");
    assert!(said.contains("Make it shorter"), "{said}");
    // Still planning: nothing that changes a file is offered.
    assert!(!offered(&fake, 1).contains(&"Write".to_string()));
}

#[tokio::test]
async fn only_plan_mode_has_a_plan_to_approve() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![says("hi")]);
    talk(
        &chat(&fake, Provider::Ollama, None),
        request("hi", "ollama:m", dir.path()),
        vec![],
    )
    .await
    .0
    .unwrap();
    assert!(!offered(&fake, 0).contains(&"ExitPlanMode".to_string()));
}

#[tokio::test]
async fn a_page_is_read_without_a_question() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("WebFetch", json!({"url": "https://nowhere.invalid/"})),
        says("done"),
    ]);
    let (_, seen) = talk(
        &chat(&fake, Provider::Ollama, None),
        request("go", "ollama:m", dir.path()),
        vec![],
    )
    .await;
    assert!(asked(&seen).is_empty(), "{:?}", said(&seen));
    // It was tried, and there is no such page.
    assert!(told(&fake, 1).contains("Error"), "{}", told(&fake, 1));
}

#[tokio::test]
async fn plan_mode_offers_only_the_tools_that_look() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![says("a plan"), says("a plan")]);
    let mut turn = request("plan it", "ollama:m", dir.path());
    turn.mode = ChatMode::Plan;
    talk(&chat(&fake, Provider::Ollama, None), turn, vec![])
        .await
        .0
        .unwrap();
    assert_eq!(
        offered(&fake, 0),
        [
            "Read",
            "Glob",
            "Grep",
            "WebFetch",
            "TodoWrite",
            "Task",
            "ExitPlanMode"
        ]
    );

    let turn = request("do it", "ollama:m", dir.path());
    talk(&chat(&fake, Provider::Ollama, None), turn, vec![])
        .await
        .0
        .unwrap();
    assert_eq!(
        offered(&fake, 1),
        [
            "Read",
            "Write",
            "Edit",
            "Glob",
            "Grep",
            "Bash",
            "WebFetch",
            "TodoWrite",
            "Task"
        ]
    );
}

#[tokio::test]
async fn files_stay_inside_the_folder_even_when_the_person_says_yes() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir
        .path()
        .parent()
        .unwrap()
        .join("flowagent-chat-outside.txt");
    let fake = serve(vec![
        calls(
            "Write",
            json!({"file_path": outside.to_string_lossy(), "content": "x"}),
        ),
        says("done"),
    ]);
    let (_, seen) = talk(
        &chat(&fake, Provider::Ollama, None),
        request("go", "ollama:m", dir.path()),
        vec![Reply::Allow],
    )
    .await;
    assert!(!outside.exists());
    // The rule refuses it before the person is asked about something that cannot happen.
    assert!(asked(&seen).is_empty(), "{:?}", said(&seen));
}

#[tokio::test]
async fn a_later_turn_remembers_the_earlier_ones() {
    let saved = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![says("first answer"), says("second answer")]);
    let engine = chat(&fake, Provider::Ollama, Some(saved.path()));
    talk(&engine, request("first", "ollama:m", dir.path()), vec![])
        .await
        .0
        .unwrap();

    let mut again = request("second", "ollama:m", dir.path());
    again.session = Session::Resume("talk-1".into());
    let (_, seen) = talk(&engine, again, vec![]).await;
    // The conversation goes on under the same id.
    assert_eq!(seen[0], Seen::Started);

    let messages = fake.requests()[1]["messages"].as_array().unwrap().clone();
    let roles: Vec<&str> = messages
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["system", "user", "assistant", "user"]);
    assert_eq!(messages[1]["content"], "first");
    assert_eq!(messages[2]["content"], "first answer");
    assert_eq!(messages[3]["content"], "second");
}

#[tokio::test]
async fn a_server_that_says_no_is_told_to_the_person_in_words() {
    let fake = serve(vec![Served::Status(
        401,
        r#"{"error":{"message":"bad key"}}"#.into(),
        None,
    )]);
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = talk(
        &chat(&fake, Provider::OpenAi, None),
        request("hi", "openai:gpt-5-mini", dir.path()),
        vec![],
    )
    .await;
    let result = result.unwrap();
    assert!(result.is_error);
    assert!(!result.text.is_empty());
    assert!(!result.text.contains("test-key"), "{}", result.text);
}

#[tokio::test]
async fn a_model_without_a_name_is_asked_for_one() {
    let fake = serve(vec![]);
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = talk(
        &chat(&fake, Provider::OpenRouter, None),
        request("hi", "openrouter:", dir.path()),
        vec![],
    )
    .await;
    let result = result.unwrap();
    assert!(result.is_error);
    assert!(result.text.contains("Choose a model"), "{}", result.text);
}

#[tokio::test]
async fn claude_models_go_to_claude_code_not_to_the_agent() {
    let fake = serve(vec![says("never asked")]);
    let dir = tempfile::tempdir().unwrap();
    // The Claude Code here does not exist, so the turn cannot start; that it tried is the point.
    let (result, _) = talk(
        &chat(&fake, Provider::Ollama, None),
        request("hi", "haiku", dir.path()),
        vec![],
    )
    .await;
    assert!(result.is_err(), "{result:?}");
    assert!(fake.requests().is_empty());
}

#[tokio::test]
async fn remote_control_is_for_claude_only() {
    let fake = serve(vec![]);
    let dir = tempfile::tempdir().unwrap();
    let (_told, hears) = unbounded_channel();
    let (events, _) = unbounded_channel();
    let error = chat(&fake, Provider::Ollama, None)
        .keep(
            request("", "ollama:m", dir.path()),
            "Noon".into(),
            hears,
            events,
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("Claude"), "{error}");
    assert!(fake.requests().is_empty());
}

/// What the model was told by the tool at the end of the request `at`.
fn told(fake: &Fake, at: usize) -> String {
    fake.requests()[at]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|m| m["role"] == "tool")
        .and_then(|m| m["content"].as_str())
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn a_list_of_steps_is_kept_without_asking_anyone() {
    let fake = serve(vec![
        calls(
            "TodoWrite",
            json!({"todos": [
                {"content": "Read the file", "status": "completed"},
                {"content": "Write the summary", "status": "in_progress"},
                {"content": "Check it", "status": "pending"},
            ]}),
        ),
        says("on it"),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let (result, seen) = talk(
        &chat(&fake, Provider::Ollama, None),
        request("plan it", "ollama:m", dir.path()),
        vec![],
    )
    .await;
    result.unwrap();
    assert!(asked(&seen).is_empty(), "{:?}", said(&seen));
    assert!(seen.contains(&Seen::Tool("TodoWrite".into())));
    let shown = told(&fake, 1);
    assert!(shown.contains("1 of 3 done"), "{shown}");
    assert!(shown.contains("[x] Read the file"), "{shown}");
    assert!(shown.contains("[~] Write the summary"), "{shown}");
    assert!(shown.contains("[ ] Check it"), "{shown}");
}

#[tokio::test]
async fn a_list_written_as_text_and_a_wrong_status_are_both_handled() {
    let fake = serve(vec![
        calls(
            "TodoWrite",
            json!({"todos": "[{\"content\": \"One\", \"status\": \"doing\"}]"}),
        ),
        calls(
            "TodoWrite",
            json!({"todos": "[{\"content\": \"One\", \"status\": \"pending\"}]"}),
        ),
        says("ok"),
    ]);
    let dir = tempfile::tempdir().unwrap();
    talk(
        &chat(&fake, Provider::Ollama, None),
        request("plan it", "ollama:m", dir.path()),
        vec![],
    )
    .await
    .0
    .unwrap();
    // The list was read from the text, and the status that is not one was named.
    let wrong = told(&fake, 1);
    assert!(
        wrong.starts_with("Error:") && wrong.contains("in_progress"),
        "{wrong}"
    );
    assert!(told(&fake, 2).contains("0 of 1 done"));
}

#[tokio::test]
async fn a_helper_looks_through_the_folder_and_only_its_report_comes_back() {
    let fake = serve(vec![
        calls("Task", json!({"prompt": "Find which fruit the notes name"})),
        says("The fruit is plum"),
        says("It is plum"),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let (result, seen) = talk(
        &chat(&fake, Provider::Ollama, None),
        request("which fruit?", "ollama:m", dir.path()),
        vec![],
    )
    .await;
    let result = result.unwrap();
    assert_eq!(result.text, "It is plum");
    // Looking is no one's to ask about, and the helper is not asked about either.
    assert!(asked(&seen).is_empty(), "{:?}", said(&seen));

    // The helper starts fresh, with the job and nothing else, and may only look.
    let helper = &fake.requests()[1];
    assert_eq!(
        helper["messages"][1],
        json!({"role": "user", "content": "Find which fruit the notes name"})
    );
    assert_eq!(offered(&fake, 1), ["Read", "Glob", "Grep"]);
    // Only its report went back to the conversation.
    assert!(told(&fake, 2).contains("The fruit is plum"));
    // What it used is counted: 20 + 10 + 10 in, 8 + 5 + 5 out.
    assert_eq!((result.input_tokens, result.output_tokens), (40, 18));
}

#[tokio::test]
async fn a_helper_that_is_given_no_job_says_so() {
    let fake = serve(vec![calls("Task", json!({"description": "x"})), says("ok")]);
    let dir = tempfile::tempdir().unwrap();
    talk(
        &chat(&fake, Provider::Ollama, None),
        request("go", "ollama:m", dir.path()),
        vec![],
    )
    .await
    .0
    .unwrap();
    // Refused before it started, naming what was needed.
    let shown = told(&fake, 1);
    assert!(
        shown.contains("missing required argument(s): prompt"),
        "{shown}"
    );
    assert_eq!(fake.requests().len(), 2, "no helper was started");
}

fn skill(dir: &Path, name: &str, about: &str, body: &str) {
    let folder = dir.join("skills").join(name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {about}\n---\n{body}\n"),
    )
    .unwrap();
}

#[tokio::test]
async fn skills_are_listed_and_read_when_the_model_asks_for_one() {
    let folder = tempfile::tempdir().unwrap();
    skill(
        folder.path(),
        "pdf",
        "Make a PDF from text",
        "Step one: do it.",
    );
    skill(
        folder.path(),
        "flows",
        "Write a flow file",
        "Flows are markdown.",
    );
    let fake = serve(vec![
        calls("Skill", json!({"name": "pdf"})),
        calls("Skill", json!({"name": "flowagent:flows"})),
        calls("Skill", json!({"name": "nope"})),
        calls("Skill", json!({"name": "../pdf"})),
        says("done"),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let mut turn = request("make a pdf", "ollama:m", dir.path());
    turn.plugin_dir = Some(folder.path().to_path_buf());
    let (result, seen) = talk(&chat(&fake, Provider::Ollama, None), turn, vec![]).await;
    result.unwrap();
    assert!(asked(&seen).is_empty(), "{:?}", said(&seen));

    // The model is told what there is without asking.
    let system = fake.requests()[0]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(system.contains("pdf: Make a PDF from text"), "{system}");
    assert!(system.contains("flows: Write a flow file"), "{system}");
    assert!(offered(&fake, 0).contains(&"Skill".to_string()));

    let first = told(&fake, 1);
    assert!(first.contains("Step one: do it."), "{first}");
    assert!(
        !first.contains("description:"),
        "the front matter is not repeated: {first}"
    );
    assert!(told(&fake, 2).contains("Flows are markdown."));
    // A name that is not there says which are, and a path is never followed.
    let missing = told(&fake, 3);
    assert!(
        missing.contains("no skill called nope") && missing.contains("pdf"),
        "{missing}"
    );
    let sneaky = told(&fake, 4);
    assert!(sneaky.contains("no skill called"), "{sneaky}");
}

#[tokio::test]
async fn without_skills_there_is_no_skill_tool() {
    let fake = serve(vec![says("hi")]);
    let dir = tempfile::tempdir().unwrap();
    talk(
        &chat(&fake, Provider::Ollama, None),
        request("hi", "ollama:m", dir.path()),
        vec![],
    )
    .await
    .0
    .unwrap();
    assert!(!offered(&fake, 0).contains(&"Skill".to_string()));
}

fn instructions(fake: &Fake, at: usize) -> String {
    fake.requests()[at]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn a_model_is_told_to_do_the_work_and_not_to_hand_it_back() {
    // Small models explain how a thing is done unless they are told to do it.
    let fake = serve(vec![says("ok")]);
    let dir = tempfile::tempdir().unwrap();
    talk(
        &chat(&fake, Provider::Ollama, None),
        request("make a notes folder", "ollama:m", dir.path()),
        vec![],
    )
    .await
    .0
    .unwrap();
    let told = instructions(&fake, 0);
    assert!(told.contains("do it yourself with your tools"), "{told}");
    assert!(
        told.contains("plan a job of several parts as flows before you change a file"),
        "{told}"
    );
    assert!(
        told.contains("do not ask for permission in words"),
        "{told}"
    );
}

#[tokio::test]
async fn a_chat_that_leaves_plan_mode_is_no_longer_told_to_only_plan() {
    let saved = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![says("My plan: write b.txt."), says("ok")]);
    let chat = chat(&fake, Provider::Ollama, Some(saved.path()));
    let mut first = request("plan it", "ollama:m", dir.path());
    first.mode = ChatMode::Plan;
    talk(&chat, first, vec![]).await.0.unwrap();
    assert!(instructions(&fake, 0).contains("only planning"));

    let mut then = request("now do it", "ollama:m", dir.path());
    then.session = Session::Resume("talk-1".into());
    talk(&chat, then, vec![]).await.0.unwrap();
    let told = instructions(&fake, 1);
    assert!(!told.contains("only planning"), "{told}");
    // What was said before is still there.
    let all = fake.requests()[1]["messages"].to_string();
    assert!(all.contains("My plan: write b.txt."), "{all}");
}

/// The stand-in program logs to one file named in the environment, so those tests take turns.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn programs() -> AnyChat {
    std::env::set_var("FLOWAGENT_GEMINI", env!("CARGO_BIN_EXE_fake-cli"));
    std::env::set_var("FLOWAGENT_CODEX", env!("CARGO_BIN_EXE_fake-cli"));
    AnyChat::new(
        ClaudeCli {
            program: "claude-is-not-used".into(),
            hide_window: false,
        },
        AgentEngine::new(Arc::new(|_| None)),
    )
}

#[tokio::test]
async fn gemini_and_codex_answer_in_the_chat_and_only_read_by_themselves() {
    let _turn = TURN.lock().await;
    let dir = tempfile::tempdir().unwrap();
    for (model, says_hi, flags) in [
        (
            "gemini:gemini-2.5-pro",
            "gemini says hi",
            vec![vec!["--approval-mode", "plan"]],
        ),
        (
            "codex:gpt-5-codex",
            "codex says hi",
            vec![vec!["--sandbox", "read-only"]],
        ),
    ] {
        // However much the person allowed, the program is only let to look.
        for mode in [
            ChatMode::Ask,
            ChatMode::Edits,
            ChatMode::Auto,
            ChatMode::Plan,
        ] {
            let log = tempfile::NamedTempFile::new().unwrap();
            std::env::set_var("FAKE_CLI_LOG", log.path());
            let mut turn = request("Say hi", model, dir.path());
            turn.mode = mode;
            let (result, seen) = talk(&programs(), turn, vec![]).await;
            assert_eq!(result.unwrap().text, says_hi, "{model} {mode:?}");
            assert_eq!(seen[0], Seen::Started, "{model}");
            assert!(seen.iter().any(|s| matches!(s, Seen::Text(_))), "{model}");
            let logged = std::fs::read_to_string(log.path()).unwrap();
            let (args, input) = logged.split_once("\n---\n").unwrap();
            let args: Vec<&str> = args.lines().collect();
            for flag in &flags {
                assert!(
                    args.windows(2).any(|w| w == flag.as_slice()),
                    "{model} {mode:?}: {args:?}"
                );
            }
            assert!(!args.contains(&"yolo"), "{model} {mode:?}: {args:?}");
            assert!(
                !args.contains(&"workspace-write"),
                "{model} {mode:?}: {args:?}"
            );
            assert!(!args.contains(&"--auto"), "{model} {mode:?}: {args:?}");
            // A chat, not a step nobody can answer.
            assert!(input.contains("Say hi"), "{input}");
            assert!(!input.contains("Nobody can answer"), "{input}");
        }
    }
}

/// One turn with a program that is asked to write a file and make a folder.
async fn making(
    model: &str,
    mode: ChatMode,
    answers: Vec<Reply>,
) -> (
    NodeResult,
    Vec<Seen>,
    tempfile::TempDir,
    Vec<(String, String)>,
) {
    let dir = tempfile::tempdir().unwrap();
    let logs = tempfile::tempdir().unwrap();
    let saved = tempfile::tempdir().unwrap();
    let log = logs.path().join("log");
    std::env::set_var("FAKE_CLI_LOG", &log);
    programs();
    let mut agent = AgentEngine::new(Arc::new(|_| None));
    agent.memory = Some(Memory::new(saved.path()));
    let chat = AnyChat::new(
        ClaudeCli {
            program: "claude-is-not-used".into(),
            hide_window: false,
        },
        agent,
    );
    let mut turn = request("make the notes", model, dir.path());
    turn.mode = mode;
    let (result, seen) = talk(&chat, turn, answers).await;
    let rounds = rounds(&log);
    (result.unwrap(), seen, dir, rounds)
}

#[tokio::test]
async fn gemini_and_codex_change_files_and_folders_by_asking_noon() {
    let _turn = TURN.lock().await;
    for model in ["gemini:gemini-2.5-pro", "codex:gpt-5-codex"] {
        let answers = vec![Reply::Allow, Reply::Allow];
        let (result, seen, dir, rounds) = making(model, ChatMode::Ask, answers).await;
        assert_eq!(result.text, "Made.", "{model}");
        // Each change is the person's to allow, as with every other model.
        assert_eq!(asked(&seen), ["Write", "Bash"], "{model}: {seen:?}");
        let written = std::fs::read_to_string(dir.path().join("notes/today.md"));
        assert_eq!(written.unwrap(), "hello", "{model}");
        assert!(dir.path().join("archive").is_dir(), "{model}");
        let first = &rounds[0].1;
        let parts = match model.starts_with("codex") {
            true => [
                "`mcp__noon__Write`",
                "`mcp__noon__Edit`",
                "`mcp__noon__Bash`",
            ],
            false => ["- Write:", "- Edit:", "- Bash:"],
        };
        for part in parts.into_iter().chain(["can only read"]) {
            assert!(first.contains(part), "{model}: {part} is missing: {first}");
        }
    }
}

#[tokio::test]
async fn a_program_changes_nothing_when_the_person_says_no_or_is_only_planning() {
    let _turn = TURN.lock().await;
    let no = vec![Reply::Deny("Not now.".into())];
    let (result, seen, dir, rounds) = making("codex:", ChatMode::Ask, no).await;
    assert_eq!(result.text, "You said no.");
    assert_eq!(asked(&seen), ["Write"]);
    assert!(!dir.path().join("notes").exists());
    let not_plan = "which is not plan mode";
    assert!(rounds[0].1.contains(not_plan), "{}", rounds[0].1);

    let (result, seen, dir, rounds) = making("codex:", ChatMode::Plan, vec![]).await;
    assert_eq!(result.text, "You said no.");
    assert!(asked(&seen).is_empty(), "{seen:?}");
    assert!(!dir.path().join("notes").exists());
    assert_eq!(result.denials, ["Write"]);
    assert!(!rounds[0].1.contains(not_plan), "{}", rounds[0].1);
}

#[tokio::test]
async fn accepting_edits_lets_a_program_write_but_still_asks_for_a_command() {
    let _turn = TURN.lock().await;
    let no = vec![Reply::Deny("no".into())];
    let (_, seen, dir, _) = making("gemini:", ChatMode::Edits, no).await;
    assert_eq!(asked(&seen), ["Bash"], "{seen:?}");
    assert!(dir.path().join("notes/today.md").is_file());
    assert!(!dir.path().join("archive").exists());
}

#[tokio::test]
async fn a_change_a_program_asked_for_that_failed_is_not_shown_as_done() {
    let _turn = TURN.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let logs = tempfile::tempdir().unwrap();
    std::env::set_var("FAKE_CLI_LOG", logs.path().join("log"));
    // A folder where the file should go, so writing it cannot work.
    std::fs::create_dir_all(dir.path().join("notes/today.md")).unwrap();
    let turn = request("make the notes", "codex:", dir.path());
    let answers = vec![Reply::Allow, Reply::Allow];
    let (_, seen) = talk(&programs(), turn, answers).await;
    assert_eq!(finished(&seen), [false, true], "{seen:?}");
}

#[tokio::test]
async fn a_program_that_is_not_installed_says_how_to_get_it() {
    let _turn = TURN.lock().await;
    std::env::set_var("FLOWAGENT_GEMINI", "this-program-does-not-exist-anywhere");
    let dir = tempfile::tempdir().unwrap();
    let engine = AnyChat::new(
        ClaudeCli {
            program: "claude-is-not-used".into(),
            hide_window: false,
        },
        AgentEngine::new(Arc::new(|_| None)),
    );
    let (result, _) = talk(&engine, request("hi", "gemini:", dir.path()), vec![]).await;
    // Either the program could not start, or it was said in words; never silence.
    match result {
        Ok(result) => assert!(result.is_error && !result.text.is_empty()),
        Err(error) => assert!(!error.to_string().is_empty()),
    }
}

/// Two tools for working with flows: one only looks, one does something.
#[derive(Debug, Default)]
struct Flows {
    calls: std::sync::Mutex<Vec<(String, serde_json::Value)>>,
}

impl flow_runner::Toolbox for Flows {
    fn tools(&self) -> Vec<flow_runner::ToolSpec> {
        vec![
            flow_runner::ToolSpec {
                name: "list_flows".into(),
                description: "Lists the saved flows.".into(),
                properties: json!({}),
                required: vec![],
                looks: true,
            },
            flow_runner::ToolSpec {
                name: "run_flow".into(),
                description: "Runs a saved flow.".into(),
                properties: json!({ "name": { "type": "string" } }),
                required: vec!["name".into()],
                looks: false,
            },
        ]
    }

    fn refuses(&self, _name: &str, input: &serde_json::Value) -> Option<String> {
        (input["name"] == "broken").then(|| "there is no flow called broken".into())
    }

    fn call<'a>(
        &'a self,
        name: &'a str,
        input: serde_json::Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = flow_runner::ToolAnswer> + Send + 'a>>
    {
        let fails = input["name"] == "fails";
        let forever = input["name"] == "forever";
        let long = input["name"] == "long";
        Box::pin(async move {
            self.calls.lock().unwrap().push((name.into(), input));
            match name {
                _ if forever => std::future::pending().await,
                _ if long => Ok("word ".repeat(7_600) + "and its last line"),
                "list_flows" => Ok("research: Researches a topic".into()),
                _ if fails => Err("the flow did not finish".into()),
                _ => Ok("the flow answered: 42".into()),
            }
        })
    }
}

#[tokio::test]
async fn the_flow_tools_are_offered_and_only_running_one_is_asked_about() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("list_flows", json!({})),
        calls("run_flow", json!({"name": "research"})),
        says("It says 42."),
    ]);
    let flows = Arc::new(Flows::default());
    let mut asked_for = request("use a flow", "ollama:m", dir.path());
    asked_for.toolbox = Some(flows.clone());
    let (result, seen) = talk(
        &chat(&fake, Provider::Ollama, None),
        asked_for,
        vec![Reply::Allow],
    )
    .await;
    assert_eq!(result.unwrap().text, "It says 42.");
    // Looking is free; running a flow is the person's to allow, under the name Claude Code uses.
    assert_eq!(asked(&seen), ["mcp__noon__run_flow"], "{:?}", said(&seen));
    let seen_calls = flows.calls.lock().unwrap();
    assert_eq!(seen_calls.len(), 2);
    assert_eq!(seen_calls[1].0, "run_flow");
    assert!(offered(&fake, 0).contains(&"list_flows".to_string()));
    assert!(offered(&fake, 0).contains(&"run_flow".to_string()));
}

/// The same, with ways to the web of its own.
#[derive(Debug)]
struct Online(Flows, &'static [&'static str]);

impl flow_runner::Toolbox for Online {
    fn tools(&self) -> Vec<flow_runner::ToolSpec> {
        let mut tools = self.0.tools();
        let more = self.1.iter().map(|name| flow_runner::ToolSpec {
            name: name.to_string(),
            ..self.0.tools()[0].clone()
        });
        tools.extend(more);
        tools
    }

    fn call<'a>(
        &'a self,
        name: &'a str,
        input: serde_json::Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = flow_runner::ToolAnswer> + Send + 'a>>
    {
        self.0.call(name, input)
    }
}

#[tokio::test]
async fn noons_ways_to_the_web_take_the_place_of_the_simple_ones() {
    let dir = tempfile::tempdir().unwrap();
    let search = Search::new(|_| async { Ok(Vec::new()) });
    for (ours, searches, fetches) in [
        (&["list_flows"][..], true, true),
        // Without a tool that looks something up, the plain search is the only one there is.
        (&["browser_navigate"], true, false),
        (&["research", "browser_navigate"], false, false),
    ] {
        let fake = serve(vec![says("hello")]);
        let chat = searching(&fake, Provider::Ollama, None, Some(search.clone()));
        let mut turn = request("hi", "ollama:m", dir.path());
        turn.toolbox = Some(Arc::new(Online(Flows::default(), ours)));
        talk(&chat, turn, vec![]).await.0.unwrap();

        let has = |name: &str| offered(&fake, 0).contains(&name.to_string());
        assert_eq!(
            (has("WebSearch"), has("WebFetch")),
            (searches, fetches),
            "{ours:?}"
        );
    }
}

/// The same, but the list the model is given names only the first.
#[derive(Debug, Default)]
struct Few(Flows);

impl flow_runner::Toolbox for Few {
    fn tools(&self) -> Vec<flow_runner::ToolSpec> {
        self.0.tools()[..1].to_vec()
    }

    fn looks(&self, name: &str) -> Option<bool> {
        self.0.looks(name)
    }

    fn call<'a>(
        &'a self,
        name: &'a str,
        input: serde_json::Value,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = flow_runner::ToolAnswer> + Send + 'a>>
    {
        self.0.call(name, input)
    }
}

#[tokio::test]
async fn a_tool_that_is_not_in_the_list_can_still_be_called_and_is_asked_about() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("run_flow", json!({"name": "research"})),
        says("It says 42."),
    ]);
    let few = Arc::new(Few::default());
    let mut asked_for = request("use a flow", "ollama:m", dir.path());
    asked_for.toolbox = Some(few.clone());

    let engine = chat(&fake, Provider::Ollama, None);
    let (result, seen) = talk(&engine, asked_for, vec![Reply::Allow]).await;

    assert_eq!(result.unwrap().text, "It says 42.");
    assert!(!offered(&fake, 0).contains(&"run_flow".to_string()));
    assert_eq!(asked(&seen), ["mcp__noon__run_flow"], "{:?}", said(&seen));
    assert_eq!(few.0.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_no_to_running_a_flow_does_not_run_it() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("run_flow", json!({"name": "research"})),
        says("Understood."),
    ]);
    let flows = Arc::new(Flows::default());
    let mut asked_for = request("go", "ollama:m", dir.path());
    asked_for.toolbox = Some(flows.clone());
    let (result, _) = talk(
        &chat(&fake, Provider::Ollama, None),
        asked_for,
        vec![Reply::Deny("Not now.".into())],
    )
    .await;
    assert_eq!(result.unwrap().text, "Understood.");
    assert!(flows.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_call_that_cannot_work_is_told_to_be_put_right_and_nobody_is_asked() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("run_flow", json!({"name": "broken"})),
        says("I will fix it."),
    ]);
    let flows = Arc::new(Flows::default());
    let mut asked_for = request("go", "ollama:m", dir.path());
    asked_for.toolbox = Some(flows.clone());
    let (result, seen) = talk(&chat(&fake, Provider::Ollama, None), asked_for, vec![]).await;

    assert_eq!(result.unwrap().text, "I will fix it.");
    assert!(asked(&seen).is_empty(), "{:?}", said(&seen));
    assert!(flows.calls.lock().unwrap().is_empty());
    let told = fake.requests()[1]["messages"].to_string();
    assert!(
        told.contains("Error: there is no flow called broken"),
        "{told}"
    );
    assert!(!told.contains("Do not try this again"), "{told}");
    // Its row does not say it was done.
    assert_eq!(finished(&seen), [false], "{:?}", said(&seen));
}

#[tokio::test]
async fn a_long_guide_of_noons_reaches_the_model_whole() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("list_flows", json!({"name": "long"})),
        says("I read it."),
    ]);
    let mut asked_for = request("go", "ollama:m", dir.path());
    asked_for.toolbox = Some(Arc::new(Flows::default()));

    let engine = chat(&fake, Provider::Ollama, None);
    talk(&engine, asked_for, vec![]).await.0.unwrap();

    let told = fake.requests()[1]["messages"].to_string();
    assert!(told.contains("and its last line"), "{} letters", told.len());
}

#[tokio::test]
async fn a_tool_that_failed_is_not_shown_as_done() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("run_flow", json!({"name": "fails"})),
        calls("Read", json!({"file_path": "not-there.txt"})),
        calls("list_flows", json!({})),
        says("Two of those did not work."),
    ]);
    let mut asked_for = request("go", "ollama:m", dir.path());
    asked_for.toolbox = Some(Arc::new(Flows::default()));
    let (_, seen) = talk(
        &chat(&fake, Provider::Ollama, None),
        asked_for,
        vec![Reply::Allow],
    )
    .await;
    assert_eq!(finished(&seen), [false, false, true], "{:?}", said(&seen));
}

#[tokio::test]
async fn auto_runs_a_flow_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("run_flow", json!({"name": "research"})),
        says("Done."),
    ]);
    let flows = Arc::new(Flows::default());
    let mut asked_for = request("go", "ollama:m", dir.path());
    asked_for.mode = ChatMode::Auto;
    asked_for.toolbox = Some(flows.clone());
    let (_, seen) = talk(&chat(&fake, Provider::Ollama, None), asked_for, vec![]).await;
    assert!(asked(&seen).is_empty(), "{:?}", said(&seen));
    assert_eq!(flows.calls.lock().unwrap().len(), 1);
}

/// The turns the stand-in program took in one conversation: (its arguments, its input).
fn rounds(log: &Path) -> Vec<(String, String)> {
    std::fs::read_to_string(format!("{}.rounds", log.display()))
        .unwrap_or_default()
        .split("\n=====\n")
        .filter_map(|one| {
            let (args, input) = one.split_once("\n---\n")?;
            Some((args.to_string(), input.to_string()))
        })
        .collect()
}

/// One conversation with a program that asks for the flow tools: what happened, what
/// the tools were asked, and what the program was given each time.
async fn with_flows(
    model: &str,
    answer: Reply,
    memory: Option<&Path>,
) -> (
    NodeResult,
    Vec<Seen>,
    Vec<(String, Value)>,
    Vec<(String, String)>,
) {
    let dir = tempfile::tempdir().unwrap();
    let logs = tempfile::tempdir().unwrap();
    let log = logs.path().join("log");
    std::env::set_var("FAKE_CLI_LOG", &log);
    let flows = Arc::new(Flows::default());
    let mut turn = request("use the flows", model, dir.path());
    turn.toolbox = Some(flows.clone());
    let mut chat = programs();
    if let Some(saved) = memory {
        let mut agent = AgentEngine::new(Arc::new(|_| None));
        agent.memory = Some(Memory::new(saved));
        chat = AnyChat::new(
            ClaudeCli {
                program: "claude-is-not-used".into(),
                hide_window: false,
            },
            agent,
        );
    }
    let (result, seen) = talk(&chat, turn, vec![answer]).await;
    let called = flows.calls.lock().unwrap().clone();
    (result.unwrap(), seen, called, rounds(&log))
}

fn words(seen: &[Seen]) -> String {
    seen.iter()
        .filter_map(|s| match s {
            Seen::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// While it lives, the stand-in Codex is one from before Codex used tools it is given.
struct OlderCodex;

impl OlderCodex {
    fn that(what: &str) -> Self {
        std::env::set_var("FAKE_CODEX_OLD", what);
        Self
    }
}

impl Drop for OlderCodex {
    fn drop(&mut self) {
        std::env::remove_var("FAKE_CODEX_OLD");
    }
}

#[tokio::test]
async fn codex_has_noons_tools_in_its_own_list_and_uses_them_as_it_goes() {
    let _turn = TURN.lock().await;
    let saved = tempfile::tempdir().unwrap();
    let (result, seen, called, rounds) =
        with_flows("codex:gpt-5-codex", Reply::Allow, Some(saved.path())).await;
    assert_eq!(result.text, "done: 42");
    assert_eq!(
        called,
        [
            ("list_flows".to_string(), json!({})),
            ("run_flow".to_string(), json!({"name": "research"})),
        ]
    );
    // Noon's rules hold: looking is free, and running a flow is the person's to allow.
    assert_eq!(asked(&seen), ["mcp__noon__run_flow"]);
    // Codex tells of each call too, and still each has one row.
    let rows: Vec<&Seen> = seen.iter().filter(|s| matches!(s, Seen::Tool(_))).collect();
    let row = |name: &str| Seen::Tool(name.into());
    assert_eq!(rows, [&row("list_flows"), &row("run_flow")]);
    assert_eq!(finished(&seen), [true, true], "{seen:?}");

    // All of it within one turn, and nothing about blocks to write.
    assert_eq!(rounds.len(), 1, "{rounds:?}");
    let (args, input) = &rounds[0];
    assert!(input.contains("`mcp__noon__` and its name"), "{input}");
    assert!(!input.contains("tool_call"), "{input}");
    // Others on the computer can read a command line, so the secret is not in it.
    assert!(args.contains("bearer_token_env_var"), "{args}");
    assert!(!args.contains("Bearer"), "{args}");
}

#[tokio::test]
async fn a_call_codex_gives_up_does_not_hold_up_the_next() {
    let _turn = TURN.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let mut turn = request("give up on it", "codex:", dir.path());
    turn.toolbox = Some(Arc::new(Flows::default()));
    let chat = programs();
    let talking = talk(&chat, turn, vec![Reply::Allow, Reply::Allow]);
    let most = std::time::Duration::from_secs(30);
    let (result, seen) = tokio::time::timeout(most, talking).await.expect("held up");
    assert_eq!(result.unwrap().text, "done: 42", "{seen:?}");
    assert_eq!(finished(&seen), [false, true, true], "{seen:?}");
}

#[tokio::test]
async fn gemini_and_an_older_codex_work_with_flows_by_asking_in_words() {
    let _turn = TURN.lock().await;
    let _older = OlderCodex::that("stops");
    for (model, resumes) in [
        ("gemini:gemini-2.5-pro", "--resume g-1"),
        ("codex:gpt-5-codex", "resume t-1"),
    ] {
        let saved = tempfile::tempdir().unwrap();
        let (result, seen, called, rounds) =
            with_flows(model, Reply::Allow, Some(saved.path())).await;
        assert_eq!(result.text, "done: 42", "{model}");
        assert_eq!(
            called,
            [
                ("list_flows".to_string(), json!({})),
                ("run_flow".to_string(), json!({"name": "research"})),
            ],
            "{model}"
        );
        // Looking is free; running a flow is the person's to allow, as for every model.
        assert_eq!(asked(&seen), ["mcp__noon__run_flow"], "{model}");
        assert!(seen.contains(&Seen::Tool("list_flows".into())), "{seen:?}");
        assert!(seen.contains(&Seen::Tool("run_flow".into())), "{seen:?}");
        assert_eq!(finished(&seen), [true, true], "{model}: {seen:?}");
        // The block the model wrote is for Noon, not for the person.
        let shown = words(&seen);
        assert!(!shown.contains("tool_call"), "{model}: {shown}");
        assert!(shown.contains("Let me see the flows."), "{model}: {shown}");
        assert!(shown.contains("done: 42"), "{model}: {shown}");
        assert_eq!(seen.iter().filter(|s| **s == Seen::Started).count(), 1);
        // Three turns' worth of words, counted once each.
        assert_eq!(
            (result.input_tokens, result.output_tokens),
            (30, 15),
            "{model}"
        );

        // The program was told what there is, and what came of each call.
        assert_eq!(rounds.len(), 3, "{model}: {rounds:?}");
        let first = &rounds[0].1;
        for part in [
            "- list_flows:",
            "- run_flow:",
            "<tool_call>",
            "use the flows",
        ] {
            assert!(first.contains(part), "{model}: {part} is missing: {first}");
        }
        assert!(
            rounds[1].1.contains("research: Researches a topic"),
            "{model}"
        );
        assert!(rounds[2].1.contains("the flow answered: 42"), "{model}");
        for (args, input) in &rounds[1..] {
            // It goes on in its own conversation, so nothing is said twice.
            assert!(args.contains(resumes), "{model}: {args}");
            assert!(!input.contains("use the flows"), "{model}: {input}");
        }
    }
}

#[tokio::test]
async fn a_no_to_a_program_is_told_to_it_and_nothing_runs() {
    let _turn = TURN.lock().await;
    let saved = tempfile::tempdir().unwrap();
    let (result, seen, called, _) =
        with_flows("codex:", Reply::Deny("Not now.".into()), Some(saved.path())).await;
    assert_eq!(result.text, "You said no.");
    assert_eq!(called.len(), 1, "{called:?}");
    assert_eq!(finished(&seen), [true, false], "{seen:?}");
    assert_eq!(result.denials, ["run_flow"]);
}

#[tokio::test]
async fn a_program_whose_conversation_cannot_be_reopened_is_told_it_all_again() {
    let _turn = TURN.lock().await;
    let (result, _, _, rounds) = with_flows("gemini:gemini-2.5-pro", Reply::Allow, None).await;
    assert_eq!(result.text, "done: 42");
    assert_eq!(rounds.len(), 3);
    let last = &rounds[2].1;
    for part in [
        "use the flows",
        "Let me see the flows.",
        "research: Researches a topic",
        "the flow answered: 42",
    ] {
        assert!(last.contains(part), "{part} is missing: {last}");
    }
    assert!(!rounds[2].0.contains("--resume"), "{}", rounds[2].0);
}

#[tokio::test]
async fn a_program_that_misspells_a_tool_is_told_rather_than_left_unanswered() {
    let _turn = TURN.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let logs = tempfile::tempdir().unwrap();
    let log = logs.path().join("log");
    std::env::set_var("FAKE_CLI_LOG", &log);
    let mut turn = request("misspell it", "gemini:", dir.path());
    turn.toolbox = Some(Arc::new(Flows::default()));
    let (result, _) = talk(&programs(), turn, vec![]).await;
    assert_eq!(result.unwrap().text, "Sorry.");
    let rounds = rounds(&log);
    assert_eq!(rounds.len(), 2, "{rounds:?}");
    assert!(rounds[1].1.contains("list_flows, run_flow"), "{rounds:?}");
}

#[tokio::test]
async fn a_model_without_tools_is_told_of_the_new_ones_when_its_plan_is_approved() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        Served::Status(400, r#"{"error":"m does not support tools"}"#.into(), None),
        says("<tool_call>{\"name\": \"ExitPlanMode\", \"arguments\": {\"plan\": \"Write a file\"}}</tool_call>"),
        says("Ready."),
    ]);
    let mut turn = request("plan it", "ollama:m", dir.path());
    turn.mode = ChatMode::Plan;
    let (result, _) = talk(
        &chat(&fake, Provider::Ollama, None),
        turn,
        vec![Reply::Allow],
    )
    .await;
    assert_eq!(result.unwrap().text, "Ready.");
    let sheet = |at: usize| {
        fake.requests()[at]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert!(!sheet(1).contains("- Write:"), "{}", sheet(1));
    let after = sheet(2);
    assert!(after.contains("- Write:"), "{after}");
    // The new list takes the old one's place.
    assert_eq!(after.matches("- Read:").count(), 1, "{after}");
}

#[tokio::test]
async fn a_later_message_to_a_program_does_not_repeat_the_list_it_has() {
    let _turn = TURN.lock().await;
    let saved = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let logs = tempfile::tempdir().unwrap();
    let log = logs.path().join("log");
    std::env::set_var("FAKE_CLI_LOG", &log);
    programs();
    let mut agent = AgentEngine::new(Arc::new(|_| None));
    agent.memory = Some(Memory::new(saved.path()));
    let chat = AnyChat::new(
        ClaudeCli {
            program: "claude-is-not-used".into(),
            hide_window: false,
        },
        agent,
    );
    for session in [
        Session::New("talk-9".into()),
        Session::Resume("talk-9".into()),
    ] {
        let mut turn = request("use the flows", "gemini:", dir.path());
        turn.session = session;
        turn.toolbox = Some(Arc::new(Flows::default()));
        talk(&chat, turn, vec![Reply::Allow]).await.0.unwrap();
    }
    let rounds = rounds(&log);
    assert_eq!(rounds.len(), 6, "{rounds:?}");
    assert!(rounds[0].1.contains("- run_flow:"), "{}", rounds[0].1);
    let later = &rounds[3];
    assert!(later.0.contains("--resume g-1"), "{}", later.0);
    assert!(later.1.contains("use the flows"), "{}", later.1);
    assert!(!later.1.contains("- run_flow:"), "{}", later.1);
}

#[tokio::test]
async fn a_codex_that_takes_no_notice_of_the_tools_it_is_given_is_told_of_them_in_words() {
    let _turn = TURN.lock().await;
    let _older = OlderCodex::that("passes");
    let (result, seen, called, rounds) = with_flows("codex:", Reply::Allow, None).await;
    assert_eq!(result.text, "done: 42");
    assert_eq!(called.len(), 2, "{called:?}");
    assert_eq!(seen.iter().filter(|s| **s == Seen::Started).count(), 1);
    // The first try is lost. The three after it are told what to write.
    assert_eq!(rounds.len(), 4, "{rounds:?}");
    assert!(!rounds[0].1.contains("- run_flow:"), "{}", rounds[0].1);
    assert!(rounds[1].1.contains("- run_flow:"), "{}", rounds[1].1);
}

/// A chat with the stand-in Codex that may stay open, and what it left behind.
struct WithCodex {
    chat: AnyChat,
    held: Held,
    flows: Arc<Flows>,
    dir: tempfile::TempDir,
    _saved: tempfile::TempDir,
    logs: tempfile::TempDir,
}

impl WithCodex {
    fn new() -> Self {
        let (dir, saved, logs) = (
            tempfile::tempdir(),
            tempfile::tempdir(),
            tempfile::tempdir(),
        );
        let (saved, logs) = (saved.unwrap(), logs.unwrap());
        std::env::set_var("FAKE_CLI_LOG", logs.path().join("log"));
        programs();
        let mut agent = AgentEngine::new(Arc::new(|_| None));
        agent.memory = Some(Memory::new(saved.path()));
        let claude = ClaudeCli {
            program: "claude-is-not-used".into(),
            hide_window: false,
        };
        Self {
            chat: AnyChat::new(claude, agent),
            held: Held::default(),
            flows: Arc::new(Flows::default()),
            dir: dir.unwrap(),
            _saved: saved,
            logs,
        }
    }

    /// A message that may leave Codex open. The first one begins the conversation.
    fn message(&self, text: &str) -> ChatRequest {
        let mut turn = request(text, "codex:gpt-fake", self.dir.path());
        turn.effort = Some("low".into());
        turn.toolbox = Some(self.flows.clone());
        turn.stays = Some(Stays {
            held: self.held.clone(),
            needs: Vec::new(),
        });
        if text != "begin" {
            turn.session = Session::Resume("talk-1".into());
        }
        turn
    }

    async fn says(&self, text: &str) -> (NodeResult, Vec<Seen>) {
        let (result, seen) = talk(&self.chat, self.message(text), vec![Reply::Allow]).await;
        (result.unwrap(), seen)
    }

    /// What the ones that were open noted, and which of them did.
    fn opened(&self) -> Vec<(usize, String)> {
        let text = std::fs::read_to_string(self.logs.path().join("log.open")).unwrap_or_default();
        let mut programs = Vec::new();
        let mut noted = Vec::new();
        for line in text.lines() {
            let (program, what) = line.split_once(' ').unwrap();
            if !programs.contains(&program) {
                programs.push(program);
            }
            let at = programs.iter().position(|one| *one == program);
            noted.push((at.unwrap(), what.to_string()));
        }
        noted
    }

    /// The arguments of the last one that was started for one message.
    fn once(&self) -> String {
        let log = std::fs::read_to_string(self.logs.path().join("log")).unwrap();
        log.split("\n---\n").next().unwrap().replace('\n', " ")
    }
}

const GOES_ON: &str = r#"goes on with "t-1", "read-only" without apps plugins"#;

#[tokio::test]
async fn a_codex_that_goes_on_with_a_chat_stays_open_for_the_next_message() {
    let _turn = TURN.lock().await;
    let codex = WithCodex::new();
    // One that is begun by an open Codex would stand among the person's own in its app.
    assert_eq!(codex.says("begin").await.0.text, "codex says hi");
    assert_eq!(codex.opened(), []);

    let (result, seen) = codex.says("use the flows").await;
    assert_eq!(result.text, "done: 42");
    assert_eq!(words(&seen), "Let me see the flows.done: 42");
    assert_eq!(asked(&seen), ["mcp__noon__run_flow"]);
    assert_eq!(finished(&seen), [true, true], "{seen:?}");
    // What this message took, not the whole conversation, and how full that is now.
    assert_eq!((result.input_tokens, result.output_tokens), (200, 20));
    assert!(seen.contains(&Seen::Context(100)), "{seen:?}");

    let (result, seen) = codex.says("ask for leave").await;
    assert_eq!(result.text, "still here");
    // In pieces, as it says it, and nothing of what its helpers say.
    let texts: Vec<_> = seen.iter().filter(|s| matches!(s, Seen::Text(_))).collect();
    let piece = |text: &str| Seen::Text(text.into());
    assert_eq!(texts, [&piece("still"), &piece(" here")]);
    assert_eq!(seen.iter().filter(|s| **s == Seen::Started).count(), 1);

    std::fs::write(codex.dir.path().join("window.png"), "x").unwrap();
    codex.says("look at @window.png").await;

    let noted = codex.opened();
    assert_eq!(noted.len(), 4, "{noted:?}");
    assert_eq!(noted[0], (0, GOES_ON.to_string()));
    for ((program, turn), pictures) in noted[1..].iter().zip(["", "", "String(\"localImage\")"]) {
        assert_eq!(*program, 0, "{noted:?}");
        let told = format!("turn with \"gpt-fake\" \"low\" [{pictures}]");
        assert!(turn.starts_with(&told), "{turn}");
    }
    codex.held.end().await;
}

#[tokio::test]
async fn an_early_start_opens_codex_only_for_a_chat_that_goes_on() {
    let _turn = TURN.lock().await;
    let codex = WithCodex::new();
    codex.chat.ahead(codex.message("begin")).await;
    codex.says("begin").await;
    assert_eq!(codex.opened(), []);

    codex.chat.ahead(codex.message("")).await;
    codex.chat.ahead(codex.message("")).await;
    assert_eq!(codex.opened(), [(0, GOES_ON.to_string())]);
    assert_eq!(codex.says("hello").await.0.text, "still here");
    let noted = codex.opened();
    assert_eq!(noted.len(), 2, "{noted:?}");
    assert_eq!(noted[1].0, 0, "{noted:?}");
    codex.held.end().await;
}

#[tokio::test]
async fn a_codex_that_failed_or_has_other_tools_is_opened_anew() {
    let _turn = TURN.lock().await;
    let codex = WithCodex::new();
    codex.says("begin").await;
    codex.says("hello").await;
    // Other tools: only a start can tell it.
    let mut fewer = codex.message("hello");
    fewer.toolbox = None;
    talk(&codex.chat, fewer, vec![]).await.0.unwrap();
    let (result, _) = codex.says("break it").await;
    assert!(result.is_error);
    assert!(result.text.contains("usage limit"), "{}", result.text);
    codex.says("hello").await;
    let noted = codex.opened();
    let programs: Vec<usize> = noted.iter().map(|(program, _)| *program).collect();
    assert_eq!(programs, [0, 0, 1, 1, 2, 2, 3, 3], "{noted:?}");
    codex.held.end().await;
}

#[tokio::test]
async fn a_codex_that_cannot_stay_open_answers_as_before() {
    let _turn = TURN.lock().await;
    let codex = WithCodex::new();
    codex.says("begin").await;
    let _older = OlderCodex::that("closed");
    assert_eq!(codex.says("hello").await.0.text, "codex says hi");
    assert!(codex.once().contains("resume t-1"), "{}", codex.once());
    assert_eq!(codex.opened(), []);
}

#[tokio::test]
async fn an_empty_reply_is_asked_again() {
    // Free models sometimes send back nothing at all, in the middle of a job.
    let fake = serve(vec![says(""), says("I made the folder.")]);
    let dir = tempfile::tempdir().unwrap();
    let done = talk(
        &chat(&fake, Provider::OpenRouter, None),
        request("make a folder", "openrouter:openrouter/free", dir.path()),
        vec![],
    )
    .await
    .0
    .unwrap();
    assert!(!done.is_error, "{}", done.text);
    assert_eq!(done.text, "I made the folder.");
    let again = fake.requests()[1]["messages"].to_string();
    assert!(again.contains("Your reply was empty"), "{again}");
}

#[tokio::test]
async fn a_model_that_only_ever_says_nothing_is_reported() {
    let fake = serve(vec![says(""), says("  "), says("")]);
    let dir = tempfile::tempdir().unwrap();
    let done = talk(
        &chat(&fake, Provider::OpenRouter, None),
        request("make a folder", "openrouter:openrouter/free", dir.path()),
        vec![],
    )
    .await
    .0
    .unwrap();
    assert!(done.is_error);
    assert!(done.text.contains("answered with nothing"), "{}", done.text);
    assert_eq!(fake.requests().len(), 3);
}

#[test]
fn openrouters_free_router_costs_nothing() {
    let prices = flow_agent::price::Prices::default();
    let spent = prices.cost(Provider::OpenRouter, "openrouter/free", 40_000, 4_000);
    assert_eq!(spent, 0.0);
}

#[tokio::test]
async fn a_flow_sent_back_with_changes_is_not_run_and_is_not_a_no() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("run_flow", json!({"name": "research"})),
        says("Changing it."),
    ]);
    let flows = Arc::new(Flows::default());
    let mut asked_for = request("go", "ollama:m", dir.path());
    asked_for.toolbox = Some(flows.clone());
    let (result, _) = talk(
        &chat(&fake, Provider::Ollama, None),
        asked_for,
        vec![Reply::Revise(
            "Add a check step, then send it again.".into(),
        )],
    )
    .await;
    let result = result.unwrap();
    assert!(flows.calls.lock().unwrap().is_empty());
    // It is to try again, so it is not counted as refused, and hears the words as they are.
    assert!(result.denials.is_empty(), "{:?}", result.denials);
    let said = told(&fake, 1);
    assert!(
        said.contains("Add a check step, then send it again."),
        "{said}"
    );
    assert!(!said.contains("Permission denied"), "{said}");
}

#[tokio::test]
async fn a_change_sent_back_is_not_made() {
    let dir = tempfile::tempdir().unwrap();
    let fake = serve(vec![
        calls("Write", json!({"file_path": "b.txt", "content": "new"})),
        says("ok"),
    ]);
    talk(
        &chat(&fake, Provider::Ollama, None),
        request("go", "ollama:m", dir.path()),
        vec![Reply::Revise("Call it c.txt.".into())],
    )
    .await
    .0
    .unwrap();
    assert!(!dir.path().join("b.txt").exists());
    assert!(told(&fake, 1).contains("Call it c.txt."));
}

#[tokio::test]
async fn a_chat_on_a_removed_provider_says_so() {
    let _turn = TURN.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let turn = request("Say hi", "opencode:", dir.path());
    let (result, _) = talk(&programs(), turn, vec![]).await;
    let result = result.unwrap();
    assert!(
        result.is_error && result.text.contains("OpenCode was removed"),
        "{}",
        result.text
    );
}
