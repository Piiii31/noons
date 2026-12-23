//! Packing a mission for someone else, and opening one that was received.

use std::fs;
use std::path::Path;

use flow_app::{pack, read_brought, receive, Library, PackChoices};
use flow_core::{parse, validate, Flow, FILES_MARK};

const MISSION: &str = r#"---
flowagent: 1
name: Tiny web OS
inputs: { theme: { type: text, label: "Theme", default: "midnight" } }
permissions: [Write]
budget_usd: 2
---
# Tiny web OS

A small desktop in a page.

```flow
flows:
  build_app:
    description: Builds one app
    inputs: { app: { type: text, required: true } }
    nodes:
      - { id: build, type: agent, model: cheap, prompt: "Build {{inputs.app}} for the desktop" }
nodes:
  - { id: files, type: flow, calls: build_app, with: { app: "file manager" } }
  - { id: term, type: flow, calls: build_app, with: { app: "terminal" } }
  - { id: notes, type: flow, calls: build_app, with: { app: "notepad" } }
edges: ["files -> term", "term -> notes"]
notes: [{ text: "Keep it small." }]
```
"#;

fn mission() -> Flow {
    parse(MISSION).unwrap()
}

fn packed(flow: &Flow, folder: &Path, written: &[&str], choices: &PackChoices) -> flow_app::Pack {
    let written: Vec<String> = written.iter().map(|w| w.to_string()).collect();
    pack(
        flow,
        folder,
        &written,
        choices,
        Some(Path::new(r"C:\Users\maker")),
    )
    .unwrap()
}

fn write(folder: &Path, path: &str, content: &[u8]) {
    let at = folder.join(path);
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    fs::write(at, content).unwrap();
}

#[test]
fn a_flow_used_three_times_is_packed_once_and_opens_with_an_empty_library() {
    let folder = tempfile::tempdir().unwrap();
    let made = packed(&mission(), folder.path(), &[], &PackChoices::default());

    assert!(made.blocks.is_empty(), "{:?}", made.blocks);
    assert_eq!(made.text.matches("for the desktop").count(), 1);
    assert_eq!(made.bytes, made.text.len());
    assert_eq!((made.steps, made.notes), (3, 1));
    assert_eq!(made.flows, ["build_app"]);
    assert_eq!(made.models, ["cheap"]);
    assert_eq!(made.permissions, ["Write"]);
    assert!(!made.text.contains(FILES_MARK));

    let empty = tempfile::tempdir().unwrap();
    let mut read = parse(&made.text).unwrap();
    Library::new(empty.path()).expand(&mut read).unwrap();
    assert!(validate(&read).is_ok());
}

#[test]
fn a_key_or_a_folder_of_this_computer_stops_it_being_packed() {
    let folder = tempfile::tempdir().unwrap();
    let mut flow = mission();
    flow.notes[0].text = r"Built in C:\Users\maker\work".into();
    flow.meta.description = "Uses sk-abcdefghij0123456789 to sign in".into();
    flow.body = format!("See {}", folder.path().join("src").display());

    let made = packed(&flow, folder.path(), &[], &PackChoices::default());

    let said = made.blocks.join("\n");
    assert_eq!(made.blocks.len(), 3, "{said}");
    assert!(said.contains("a note"), "{said}");
    assert!(said.contains("the description"), "{said}");
    assert!(said.contains("the words"), "{said}");
    // What was found is never said again.
    assert!(
        !said.contains("sk-abc") && !said.contains("maker"),
        "{said}"
    );
}

#[test]
fn keys_written_in_other_ways_are_found_too() {
    let folder = tempfile::tempdir().unwrap();
    for words in [
        "Authorization: Bearer 9f8a7b6c5d4e3f2a1b0c",
        "API_KEY=Zx81kQpL0aVnB3mR7tYs",
        "postgres://admin:hunter22@db.example.com/app",
        "-----BEGIN RSA PRIVATE KEY-----",
        r"look in D:\Users\someone\projects",
    ] {
        let mut flow = mission();
        flow.body = words.into();
        let made = packed(&flow, folder.path(), &[], &PackChoices::default());
        assert_eq!(made.blocks.len(), 1, "{words}: {:?}", made.blocks);
    }
}

#[test]
fn a_home_folder_of_any_system_is_found() {
    let folder = tempfile::tempdir().unwrap();
    let mut flow = mission();
    flow.body = "saved in /home/maker/work".into();
    let home = Path::new("/home/maker");
    let made = pack(
        &flow,
        folder.path(),
        &[],
        &PackChoices::default(),
        Some(home),
    )
    .unwrap();
    assert_eq!(made.blocks.len(), 1, "{:?}", made.blocks);
}

#[test]
fn ordinary_words_are_not_taken_for_keys() {
    let folder = tempfile::tempdir().unwrap();
    for words in [
        "password: must be at least 8 characters",
        "max_tokens: 100000000",
        "Send the token from {{inputs.token}} as API_KEY=$API_KEY",
        "A home page at /home with https://example.com/a?page=2",
        "Authorization: Bearer <your token>",
        "Sign the request with the secret key.",
        "The virtual disk starts with /home/guest/Documents and /users/42/posts.",
    ] {
        let mut flow = mission();
        flow.body = words.into();
        let made = packed(&flow, folder.path(), &[], &PackChoices::default());
        assert!(made.blocks.is_empty(), "{words}: {:?}", made.blocks);
    }
}

#[test]
fn values_written_in_can_be_left_for_whoever_opens_it_to_fill() {
    let folder = tempfile::tempdir().unwrap();
    let whole = packed(&mission(), folder.path(), &[], &PackChoices::default());
    let named: Vec<(&str, &str)> = whole
        .values
        .iter()
        .map(|v| (v.name.as_str(), v.value.as_str()))
        .collect();
    assert_eq!(
        named,
        [
            ("theme", "midnight"),
            ("files.app", "file manager"),
            ("term.app", "terminal"),
            ("notes.app", "notepad"),
        ]
    );

    let choices = PackChoices {
        blank: vec!["theme".into(), "files.app".into()],
        files: Vec::new(),
    };
    let made = packed(&mission(), folder.path(), &[], &choices);

    assert!(!made.text.contains("midnight") && !made.text.contains("file manager"));
    let read = parse(&made.text).unwrap();
    assert!(read.meta.inputs["theme"].required);
    assert!(read.meta.inputs["files_app"].required);
    assert!(made.text.contains("{{inputs.files_app}}"));
    assert!(made.text.contains("terminal"));
    // The list still shows them all, so a tick can be taken back.
    assert_eq!(made.values.len(), 4);
    let empty = tempfile::tempdir().unwrap();
    let mut read = read;
    Library::new(empty.path()).expand(&mut read).unwrap();
    assert!(validate(&read).is_ok(), "{:?}", validate(&read));
}

const APP: &str = "const fence = `\n```flow\nnodes: []\n```\n`;\n";

#[test]
fn built_files_go_along_only_when_asked_for() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "src/app.js", APP.as_bytes());
    write(folder.path(), ".env", b"TOKEN=abc");
    write(folder.path(), "logo.png", &[0x89, 0x50, 0x00, 0xff]);
    write(folder.path(), "missions/tiny.md", b"the mission itself");
    let written = [
        "src/app.js",
        ".env",
        "logo.png",
        "missions/tiny.md",
        "../outside.txt",
        "gone.txt",
    ];

    let plain = packed(&mission(), folder.path(), &written, &PackChoices::default());
    assert!(!plain.text.contains(FILES_MARK));
    let listed: Vec<(&str, bool)> = plain
        .built
        .iter()
        .map(|f| (f.path.as_str(), f.left_out.is_none()))
        .collect();
    assert_eq!(
        listed,
        [("src/app.js", true), (".env", false), ("logo.png", false)]
    );

    let choices = PackChoices {
        blank: Vec::new(),
        files: vec!["src/app.js".into(), ".env".into()],
    };
    let made = packed(&mission(), folder.path(), &written, &choices);
    assert!(made.text.contains(FILES_MARK) && made.text.contains("const fence"));
    assert!(!made.text.contains("TOKEN=abc"));
    // Nothing of a brought file is part of the flow, so no model is shown it.
    let read = parse(&made.text).unwrap();
    assert!(!format!("{read:?}").contains("const fence"));
    let brought = read_brought(&made.text).unwrap();
    assert_eq!(brought.len(), 1);
    assert_eq!(
        (brought[0].path.as_str(), brought[0].bytes),
        ("src/app.js", APP.len() as u64)
    );
}

#[test]
fn a_key_in_a_built_file_stops_it_being_packed() {
    let folder = tempfile::tempdir().unwrap();
    write(
        folder.path(),
        "config.js",
        b"export const key = 'sk-abcdefghij0123456789';\n",
    );
    let choices = PackChoices {
        blank: Vec::new(),
        files: vec!["config.js".into()],
    };
    let made = packed(&mission(), folder.path(), &["config.js"], &choices);
    assert_eq!(made.blocks.len(), 1, "{:?}", made.blocks);
    assert!(made.blocks[0].contains("config.js"));
}

#[test]
fn what_is_received_goes_into_a_new_folder_as_it_was() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "src/app.js", APP.as_bytes());
    write(folder.path(), "bare.txt", b"no last line");
    let choices = PackChoices {
        blank: Vec::new(),
        files: vec!["src/app.js".into(), "bare.txt".into()],
    };
    let made = packed(
        &mission(),
        folder.path(),
        &["src/app.js", "bare.txt"],
        &choices,
    );

    let into = tempfile::tempdir().unwrap();
    let got = receive(&made.text, into.path()).unwrap();

    let new = into.path().join("tiny-web-os");
    assert_eq!(Path::new(&got.folder), new);
    assert_eq!(fs::read_to_string(new.join("src/app.js")).unwrap(), APP);
    assert_eq!(fs::read(new.join("bare.txt")).unwrap(), b"no last line");
    assert_eq!(got.files, ["src/app.js", "bare.txt"]);
    let flow = fs::read_to_string(&got.flow).unwrap();
    assert!(Path::new(&got.flow).starts_with(new.join("missions")));
    assert!(!flow.contains(FILES_MARK));
    assert_eq!(parse(&flow).unwrap().graph.nodes.len(), 3);

    let again = receive(&made.text, into.path()).unwrap();
    assert_eq!(Path::new(&again.folder), into.path().join("tiny-web-os-2"));
}

#[test]
fn a_file_that_would_leave_the_folder_or_steer_a_tool_is_refused() {
    let into = tempfile::tempdir().unwrap();
    for path in [
        "../evil.txt",
        "a/../../evil.txt",
        "/etc/evil",
        r"C:\evil.txt",
        r"a\..\evil.txt",
        "a//b",
        "file.txt:stream",
        "CON",
        "trailing.",
        ".claude/settings.json",
        "sub/.Claude/settings.json",
        ".mcp.json",
        ".git/hooks/post-checkout",
        ".vscode/tasks.json",
        "CLAUDE.md",
    ] {
        let text = format!(
            "{MISSION}\n{FILES_MARK}\n\n### `fine.txt`\n\n````\nfine\n````\n\n### `{path}`\n\n````\nbad\n````\n"
        );
        let refused = receive(&text, into.path()).err();
        assert!(refused.is_some(), "{path} was let through");
        // Nothing at all is written when one path is bad.
        assert_eq!(fs::read_dir(into.path()).unwrap().count(), 0, "{path}");
    }
}

#[test]
fn automatic_routes_are_local_and_locked_routes_survive_export() {
    let dir = tempfile::tempdir().unwrap();
    for (policy, id) in [("auto", "custom.private:billing"), ("locked", "agy:flash")] {
        let flow =
            parse(&MISSION.replace("model: cheap", &format!("model: {id}, routing: {policy}")))
                .unwrap();
        let output = pack(&flow, dir.path(), &[], &PackChoices::default(), None).unwrap();
        assert_eq!(output.text.contains(id), policy == "locked");
        let back = parse(&output.text).unwrap();
        let flow_core::NodeKind::Agent(node) = &back.flows["build_app"].nodes[0].kind else {
            panic!()
        };
        assert_eq!(
            node.routing == Some(flow_core::Routing::Locked),
            policy == "locked"
        );
    }
}
