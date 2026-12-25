use flow_app::drafts::Drafts;
use flow_core::{parse, Edge, Flow, NodeKind};

const ONE: &str = "6f2c1a34-0d0e-4b52-9f0a-3c1f7a0c9b11";
const TWO: &str = "0b8d9c7e-52a1-4c1e-8f0d-1f0a2b3c4d5e";

fn flow(name: &str) -> Flow {
    let mut flow = parse(include_str!("../../../examples/flows/hello.md")).unwrap();
    flow.meta.name = name.into();
    flow
}

#[test]
fn every_unsaved_flow_is_kept_by_itself_and_comes_back_as_it_was() {
    let data = tempfile::tempdir().unwrap();
    let drafts = Drafts::new(data.path());
    assert!(drafts.list().is_empty());
    drafts
        .save(ONE, &flow("First"), Some("ideas.md".into()))
        .unwrap();
    drafts.save(TWO, &flow("Second"), None).unwrap();
    // The same one again takes the place of what was there.
    let mut changed = flow("First");
    changed.meta.description = "Changed.".into();
    drafts.save(ONE, &changed, Some("ideas.md".into())).unwrap();

    let listed = drafts.list();
    assert_eq!(listed.len(), 2);
    let first = listed.iter().find(|one| one.id == ONE).unwrap();
    assert_eq!(first.name, "First");
    assert_eq!(first.description, "Changed.");
    assert_eq!(first.path.as_deref(), Some("ideas.md"));
    assert!(first.steps > 0);
    assert!(first.saved > 1_760_000_000);

    // Another start of Noon finds them too.
    let found = Drafts::new(data.path()).load(ONE).unwrap();
    assert_eq!(found.flow, changed);
    assert_eq!(found.path.as_deref(), Some("ideas.md"));

    drafts.remove(ONE).unwrap();
    assert!(drafts.load(ONE).is_err());
    assert_eq!(drafts.list().len(), 1);
    // One that is gone already is what was wanted.
    drafts.remove(ONE).unwrap();
}

#[test]
fn a_flow_that_is_only_half_written_is_kept_all_the_same() {
    let data = tempfile::tempdir().unwrap();
    let mut half = flow("Half");
    half.graph.edges.push(Edge {
        from: "pick".into(),
        to: "nowhere".into(),
    });
    let drafts = Drafts::new(data.path());
    drafts.save(ONE, &half, None).unwrap();
    assert_eq!(drafts.load(ONE).unwrap().flow, half);
}

#[test]
fn a_flow_without_a_description_says_what_its_first_step_is_told() {
    let data = tempfile::tempdir().unwrap();
    let drafts = Drafts::new(data.path());
    let mut bare = flow("Untitled flow");
    bare.meta.description = String::new();
    let told = bare
        .graph
        .nodes
        .iter_mut()
        .find_map(|node| match &mut node.kind {
            NodeKind::Agent(step) => Some(&mut step.prompt),
            _ => None,
        });
    *told.unwrap() = "Say one".into();
    drafts.save(ONE, &bare, None).unwrap();
    assert_eq!(drafts.list()[0].description, "Say one");
}

#[test]
fn the_newest_comes_first_and_a_damaged_file_is_left_out() {
    let data = tempfile::tempdir().unwrap();
    let drafts = Drafts::new(data.path());
    drafts.save(ONE, &flow("Old"), None).unwrap();
    let file = data.path().join("drafts").join(format!("{ONE}.json"));
    let text = std::fs::read_to_string(&file).unwrap();
    let saved = drafts.list()[0].saved;
    let older = text.replace(&saved.to_string(), &(saved - 100).to_string());
    std::fs::write(&file, older).unwrap();
    drafts.save(TWO, &flow("New"), None).unwrap();
    let broken = "11111111-2222-4333-8444-555555555555";
    std::fs::write(
        data.path().join("drafts").join(format!("{broken}.json")),
        "{\"flow\": 3",
    )
    .unwrap();
    let names: Vec<String> = drafts.list().into_iter().map(|one| one.name).collect();
    assert_eq!(names, ["New", "Old"]);
}

#[test]
fn the_copy_an_older_noon_kept_is_the_first_of_them() {
    let data = tempfile::tempdir().unwrap();
    let old = data.path().join("recovery.json");
    let text =
        serde_json::json!({ "flow": flow("From before"), "path": null, "saved_at": 1_760_000_000 });
    std::fs::write(&old, text.to_string()).unwrap();
    let drafts = Drafts::new(data.path());
    let listed = drafts.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "From before");
    assert_eq!(listed[0].saved, 1_760_000_000);
    assert!(!old.exists());
    assert_eq!(drafts.list().len(), 1);
    assert_eq!(
        drafts.load(&listed[0].id).unwrap().flow,
        flow("From before")
    );
}

#[test]
fn a_name_the_window_made_up_cannot_reach_other_files() {
    let data = tempfile::tempdir().unwrap();
    std::fs::write(data.path().join("settings.json"), "{}").unwrap();
    let drafts = Drafts::new(data.path());
    for bad in ["../settings", "", "..", "a/b", "settings"] {
        assert!(drafts.save(bad, &flow("Bad"), None).is_err(), "{bad}");
        assert!(drafts.load(bad).is_err(), "{bad}");
        assert!(drafts.remove(bad).is_err(), "{bad}");
    }
    assert!(data.path().join("settings.json").exists());
}
