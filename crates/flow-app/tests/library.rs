use std::fs;
use std::path::Path;

use flow_app::{write_flow, Library};
use flow_core::{parse, to_markdown};

fn flow(name: &str, description: &str) -> flow_core::Flow {
    parse(&format!(
        "---\nflowagent: 1\nname: {name}\ndescription: {description}\n---\n```flow\nnodes:\n  - {{ id: a, type: agent, prompt: write }}\n  - {{ id: b, type: agent, prompt: check }}\nedges:\n  - a -> b\n```\n"
    ))
    .unwrap()
}

/// A flow file saved in `dir`, as the person would have saved it.
fn saved(dir: &Path, file: &str, name: &str) -> std::path::PathBuf {
    let path = dir.join(file);
    write_flow(&path, &flow(name, "Does a thing")).unwrap();
    path
}

#[test]
fn a_saved_flow_is_in_the_list_with_what_the_file_says() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let path = saved(files.path(), "news.md", "News");
    let library = Library::new(data.path());

    library.record(&path).unwrap();

    let list = library.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "News");
    assert_eq!(list[0].description, "Does a thing");
    assert_eq!(list[0].steps, 2);
    assert_eq!(list[0].path, path.to_string_lossy());
    assert!(!list[0].missing);
    assert!(list[0].saved > 0);
}

#[test]
fn saving_the_same_file_again_does_not_add_it_twice() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let path = saved(files.path(), "news.md", "News");
    let library = Library::new(data.path());

    library.record(&path).unwrap();
    library.record(&path).unwrap();

    assert_eq!(library.list().len(), 1);
}

#[test]
fn the_list_shows_what_the_file_says_now_and_not_what_it_said_when_saved() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let path = saved(files.path(), "news.md", "News");
    let library = Library::new(data.path());
    library.record(&path).unwrap();

    write_flow(&path, &flow("Daily news", "Changed")).unwrap();

    assert_eq!(library.list()[0].name, "Daily news");
}

#[test]
fn the_most_recently_written_file_comes_first() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let older = saved(files.path(), "a.md", "Older");
    let newer = saved(files.path(), "b.md", "Newer");
    let past = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&older)
        .unwrap()
        .set_modified(past)
        .unwrap();
    let library = Library::new(data.path());
    library.record(&older).unwrap();
    library.record(&newer).unwrap();

    let names: Vec<String> = library.list().into_iter().map(|one| one.name).collect();

    assert_eq!(names, ["Newer", "Older"]);
}

#[test]
fn a_file_that_was_moved_or_deleted_stays_in_the_list_as_missing() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let path = saved(files.path(), "news.md", "News");
    let library = Library::new(data.path());
    library.record(&path).unwrap();

    fs::remove_file(&path).unwrap();

    let list = library.list();
    assert_eq!(list.len(), 1);
    assert!(list[0].missing);
    assert_eq!(list[0].name, "news");
}

#[test]
fn forgetting_a_flow_takes_it_off_the_list_and_leaves_the_file() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let path = saved(files.path(), "news.md", "News");
    let library = Library::new(data.path());
    library.record(&path).unwrap();

    library.forget(&path.to_string_lossy()).unwrap();

    assert!(library.list().is_empty());
    assert!(path.exists());
}

#[test]
fn a_file_that_is_not_a_flow_is_not_recorded() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let path = files.path().join("notes.md");
    fs::write(&path, "just some notes").unwrap();
    let library = Library::new(data.path());

    assert!(library.record(&path).is_err());
    assert!(library.list().is_empty());
}

#[test]
fn a_damaged_list_file_is_an_empty_list_and_is_replaced_by_the_next_save() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    fs::write(data.path().join("library.json"), "{ not json").unwrap();
    let path = saved(files.path(), "news.md", "News");
    let library = Library::new(data.path());

    assert!(library.list().is_empty());
    library.record(&path).unwrap();

    assert_eq!(library.list().len(), 1);
}

#[test]
fn a_flow_kept_inside_the_apps_own_folder_is_not_listed() {
    // Favorites and unsaved flows live there; they have their own places on screen.
    let data = tempfile::tempdir().unwrap();
    let inside = data.path().join("favorites");
    fs::create_dir_all(&inside).unwrap();
    let path = saved(&inside, "news.md", "News");
    let library = Library::new(data.path());

    library.record(&path).unwrap();

    assert!(library.list().is_empty());
}

#[test]
fn only_the_two_hundred_newest_are_remembered() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let library = Library::new(data.path());
    for at in 0..205 {
        let path = saved(files.path(), &format!("f{at}.md"), &format!("Flow {at}"));
        library.record(&path).unwrap();
    }

    assert_eq!(library.list().len(), 200);
}

fn caller() -> flow_core::Flow {
    parse("---\nflowagent: 1\nname: Swarm\n---\n```flow\nnodes:\n  - id: r\n    type: flow\n    calls: news\n    with: {}\n    body: { nodes: [] }\n```\n").unwrap()
}

#[test]
fn a_call_is_filled_in_from_the_saved_flow_with_that_name() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let library = Library::new(data.path());
    library
        .record(&saved(files.path(), "news.md", "News"))
        .unwrap();

    let mut swarm = caller();
    library.expand(&mut swarm).unwrap();

    let flow_core::NodeKind::Flow(step) = &swarm.graph.nodes[0].kind else {
        panic!()
    };
    let ids: Vec<&str> = step.body.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["r_a", "r_b"]);
    assert!(flow_core::validate(&swarm).is_ok());
}

#[test]
fn a_call_to_a_flow_that_is_not_saved_lists_the_ones_that_are() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let library = Library::new(data.path());
    library
        .record(&saved(files.path(), "other.md", "Other"))
        .unwrap();

    let e = library.expand(&mut caller()).unwrap_err();
    assert!(
        e.contains("no saved flow is called that") && e.contains("Other"),
        "{e}"
    );
}

#[test]
fn two_flows_with_one_name_are_not_guessed_between() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let library = Library::new(data.path());
    library
        .record(&saved(files.path(), "one.md", "News"))
        .unwrap();
    library
        .record(&saved(files.path(), "two.md", "news"))
        .unwrap();

    let e = library.expand(&mut caller()).unwrap_err();
    assert!(e.contains("two saved flows have that name"), "{e}");
}

#[test]
fn the_flows_of_one_folder_come_before_the_others() {
    let data = tempfile::tempdir().unwrap();
    let (here, there) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let library = Library::new(data.path());
    std::fs::create_dir_all(here.path().join("flows")).unwrap();
    library
        .record(&saved(&here.path().join("flows"), "a.md", "Mine"))
        .unwrap();
    library
        .record(&saved(there.path(), "b.md", "Theirs"))
        .unwrap();
    let gone = saved(there.path(), "c.md", "Gone");
    library.record(&gone).unwrap();
    std::fs::remove_file(gone).unwrap();

    let names: Vec<String> = library
        .here_first(here.path())
        .into_iter()
        .map(|flow| flow.name)
        .collect();

    assert_eq!(names, ["Mine", "Theirs"]);
}

/// A flow with one step that calls each of `calls`.
fn calling(name: &str, calls: &[&str]) -> flow_core::Flow {
    let nodes: String = calls
        .iter()
        .enumerate()
        .map(|(n, called)| {
            format!("  - id: c{n}\n    type: flow\n    calls: {called}\n    with: {{}}\n    body: {{ nodes: [] }}\n")
        })
        .collect();
    parse(&format!(
        "---\nflowagent: 1\nname: {name}\n---\n```flow\nnodes:\n{nodes}```\n"
    ))
    .unwrap()
}

#[test]
fn the_flows_to_share_are_the_ones_no_other_of_them_calls() {
    let data = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let library = Library::new(data.path());
    let keep = |file: &str, flow: &flow_core::Flow| {
        let path = project.path().join(file);
        write_flow(&path, flow).unwrap();
        library.record(&path).unwrap();
    };
    keep("inner.md", &flow("inner", "The last one down"));
    keep("news.md", &calling("news", &["inner"]));
    keep("swarm.md", &calling("Swarm", &["news"]));
    keep("digest.md", &flow("digest", "By itself"));

    let tops = library.tops(
        &["Swarm", "News", "inner", "Digest", "gone"].map(String::from),
        project.path(),
    );

    let names: Vec<&str> = tops.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["Swarm", "digest"]);
}

#[test]
fn of_two_flows_with_one_name_the_one_of_the_chats_folder_is_shared() {
    let data = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let library = Library::new(data.path());
    let here = saved(project.path(), "news.md", "News");
    let there = saved(elsewhere.path(), "news.md", "News");
    library.record(&here).unwrap();
    library.record(&there).unwrap();
    let past = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&here)
        .unwrap()
        .set_modified(past)
        .unwrap();

    let found = library.tops(&["News".into()], project.path());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, here.to_string_lossy());

    // With none of that name under the folder, the latest written one is what there is.
    let other = tempfile::tempdir().unwrap();
    let found = library.tops(&["News".into()], other.path());
    assert_eq!(found[0].path, there.to_string_lossy());
}

#[test]
fn a_flow_read_to_be_shared_brings_the_flows_it_calls() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let library = Library::new(data.path());
    let news = saved(files.path(), "news.md", "news");
    library.record(&news).unwrap();
    // As a model saves it: the call is a name only.
    let swarm = files.path().join("swarm.md");
    write_flow(&swarm, &calling("Swarm", &["news"])).unwrap();
    assert!(!fs::read_to_string(&swarm).unwrap().contains("check"));

    let whole = library.whole(&swarm).unwrap();

    assert!(to_markdown(&whole).unwrap().contains("check"));
    // One that calls a flow that is not there cannot go out as if it were whole.
    let lone = files.path().join("lone.md");
    write_flow(&lone, &calling("Lone", &["missing"])).unwrap();
    assert!(library.whole(&lone).is_err());
}

#[test]
fn what_a_flow_will_use_counts_the_flows_it_calls() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let library = Library::new(data.path());
    let clean = files.path().join("clean.md");
    fs::write(
        &clean,
        "---\nflowagent: 1\nname: clean\npermissions: [Bash]\n---\n```flow\nnodes:\n  - { id: sweep, type: agent, prompt: sweep }\n```\n",
    )
    .unwrap();
    library.record(&clean).unwrap();

    // As a model saves it: the call is a name only, and the caller lists no tool.
    let filled = library.filled(&calling("Tidy", &["clean"]));

    let found = flow_runner::describe(&filled, files.path());
    assert_eq!(found.permissions, ["Bash"]);
    assert_eq!(found.nodes[0].detail, "a flow of 1 step");
    // One that cannot be filled in is told as it is.
    let lone = calling("Lone", &["missing"]);
    assert_eq!(library.filled(&lone), lone);
}

#[test]
fn a_call_is_filled_in_before_the_flow_is_checked() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    let library = Library::new(data.path());
    library
        .record(&saved(files.path(), "news.md", "news"))
        .unwrap();

    // As a model saves it: the call is a name only, and nothing is wrong with that.
    let found = library.checked(&calling("Swarm", &["news"]), files.path());
    assert_eq!(found, Vec::<String>::new());

    // One that calls a flow that is not there says which.
    let found = library.checked(&calling("Lone", &["gone"]), files.path());
    assert!(found[0].contains("gone"), "{found:?}");
}
