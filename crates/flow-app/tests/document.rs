use std::fs;

use flow_app::{pin_skills, problems, read_flow, write_flow};
use flow_core::parse;

const FLOW: &str = "---\nflowagent: 1\nname: t\n---\nNotes\n\n```flow\nnodes:\n  - { id: a, type: agent, prompt: x }\n```\n";

#[test]
fn a_flow_file_is_read_and_written() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f.md");
    fs::write(&path, FLOW).unwrap();
    let flow = read_flow(&path).unwrap();
    assert_eq!(flow.meta.name, "t");

    let copy = dir.path().join("copy.md");
    write_flow(&copy, &flow).unwrap();
    assert_eq!(read_flow(&copy).unwrap(), flow);
}

#[test]
fn files_that_are_too_big_or_not_flows_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.md");
    fs::write(&path, "x".repeat(2_000_000)).unwrap();
    assert!(read_flow(&path).unwrap_err().contains("too big"));
    fs::write(&path, "just notes").unwrap();
    assert!(read_flow(&path).unwrap_err().contains("front matter"));
    assert!(read_flow(&dir.path().join("none.md")).is_err());
}

#[test]
fn problems_lists_everything_that_would_stop_a_run() {
    let dir = tempfile::tempdir().unwrap();
    assert!(problems(&parse(FLOW).unwrap(), dir.path()).is_empty());

    let mut broken = parse(FLOW).unwrap();
    broken.graph.nodes.push(broken.graph.nodes[0].clone());
    broken.meta.budget_usd = Some(-1.0);
    let found = problems(&broken, dir.path());
    assert!(found.len() >= 2, "{found:?}");

    let skilled = parse(&FLOW.replace("prompt: x", "prompt: x, skills: [absent-zz]")).unwrap();
    let found = problems(&skilled, dir.path());
    assert!(
        found.len() == 1 && found[0].contains("absent-zz"),
        "{found:?}"
    );

    // A line that Noon could not do is said before the run, not in the middle of it.
    let lines = |steps: &str| {
        let flow = FLOW
            .replace("name: t", "name: t\npermissions: [\"Desktop(notepad)\"]")
            .replace(
                "type: agent, prompt: x",
                &format!("type: do, steps: [{steps}]"),
            );
        problems(&parse(&flow).unwrap(), dir.path())
    };
    assert_eq!(
        lines("'open \"notepad\"', 'press \"File\"'"),
        Vec::<String>::new()
    );
    let found = lines("'open \"notepad\"', press");
    assert!(
        found.len() == 1 && found[0].contains("step `a`") && found[0].contains("press"),
        "{found:?}"
    );
}

/// A skill in the folder's own skills, installed by Noon when `origin` is given.
fn skill(dir: &std::path::Path, name: &str, origin: Option<&str>) {
    let folder = dir.join(".claude").join("skills").join(name);
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("SKILL.md"),
        "---\ndescription: d\n---\nDo it.\n",
    )
    .unwrap();
    if let Some(origin) = origin {
        fs::write(folder.join(".flowagent.json"), origin).unwrap();
    }
}

#[test]
fn sharing_a_flow_says_where_its_installed_skills_come_from() {
    let dir = tempfile::tempdir().unwrap();
    let origin = format!(
        r#"{{"repo":"o/r","path":"skills/pinned-zz","sha":"{}"}}"#,
        "a".repeat(40)
    );
    skill(dir.path(), "pinned-zz", Some(&origin));
    skill(dir.path(), "hand-made-zz", None);
    let mut flow =
        parse(&FLOW.replace("prompt: x", "prompt: x, skills: [pinned-zz, hand-made-zz]")).unwrap();

    let unknown = pin_skills(&mut flow, dir.path());

    assert_eq!(unknown, vec!["hand-made-zz".to_string()]);
    let skills = &flow.meta.requires.skills;
    assert_eq!(skills.len(), 1);
    assert_eq!(
        (skills[0].repo.as_str(), skills[0].path.as_str()),
        ("o/r", "skills/pinned-zz")
    );
    assert_eq!(skills[0].git_ref, "a".repeat(40));

    // The author's own pin is kept, and nothing is listed twice.
    flow.meta.requires.skills[0].git_ref = "b".repeat(40);
    pin_skills(&mut flow, dir.path());
    assert_eq!(flow.meta.requires.skills.len(), 1);
    assert_eq!(flow.meta.requires.skills[0].git_ref, "b".repeat(40));
}

#[test]
fn a_flow_that_brings_files_may_be_bigger_than_a_flow_alone() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("big.md");
    let flow = "---\nflowagent: 1\nname: Big\n---\n```flow\nnodes:\n  - { id: a, type: agent, prompt: hi }\n```\n";
    let brought = format!(
        "{flow}\n{}\n\n### `a.txt`\n\n````\n{}\n````\n",
        flow_core::FILES_MARK,
        "x".repeat(2 * 1024 * 1024)
    );
    std::fs::write(&path, brought).unwrap();
    assert_eq!(flow_app::read_flow(&path).unwrap().graph.nodes.len(), 1);

    // The flow itself is still held to its own size.
    let swollen = flow.replace("prompt: hi", &format!("prompt: {}", "x".repeat(2 << 20)));
    std::fs::write(&path, swollen).unwrap();
    assert!(flow_app::read_flow(&path).unwrap_err().contains("too big"));
}
