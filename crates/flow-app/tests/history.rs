use std::collections::BTreeMap;
use std::fs;
use std::thread::sleep;
use std::time::Duration;

use flow_app::{HelperRecord, History, NewRun, NodeStatus, RunStatus, Trigger};
use flow_runner::{HelperNews, RunEvent, RunReport, Why};

fn new_run(flow: &str) -> NewRun {
    NewRun {
        flow: flow.into(),
        workdir: "some/folder".into(),
        inputs: BTreeMap::from([("topic".to_string(), "tea".to_string())]),
        trigger: Trigger::Manual,
        source: None,
        text: None,
        user_settings: false,
    }
}

fn finished(node: &str, output: &str, cost_usd: f64) -> RunEvent {
    RunEvent::Finished {
        node: node.into(),
        cost_usd,
        input_tokens: 100,
        output_tokens: 10,
        output: output.into(),
    }
}

#[test]
fn a_finished_run_is_saved_and_listed() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Ideas")).unwrap();
    assert_eq!(history.list()[0].status, RunStatus::Running);

    recorder.event(&RunEvent::Started("a".into()));
    recorder.event(&finished("a", "five ideas", 0.5));
    let report = RunReport {
        cost_usd: 0.5,
        ..Default::default()
    };
    let id = recorder.finish(Some(&report)).id;

    let listed = history.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].flow, "Ideas");
    assert_eq!(listed[0].status, RunStatus::Succeeded);
    assert_eq!(
        (
            listed[0].cost_usd,
            listed[0].input_tokens,
            listed[0].output_tokens
        ),
        (0.5, 100, 10)
    );
    assert!(listed[0].finished.is_some());
    assert!(listed[0].nodes.is_empty(), "the list leaves outputs out");

    let record = history.load(&id).unwrap();
    assert_eq!(record.inputs["topic"], "tea");
    assert_eq!(record.nodes[0].output, "five ideas");
    assert_eq!(record.nodes[0].status, NodeStatus::Done);
}

#[test]
fn a_node_that_runs_again_keeps_its_last_output_and_adds_up() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Loop")).unwrap();
    for (output, cost) in [("draft", 0.25), ("better", 0.5)] {
        recorder.event(&RunEvent::Started("write".into()));
        recorder.event(&finished("write", output, cost));
    }
    let record = recorder.finish(Some(&RunReport::default()));
    assert_eq!(record.nodes.len(), 1);
    let node = &record.nodes[0];
    assert_eq!(
        (
            node.runs,
            node.output.as_str(),
            node.cost_usd,
            node.input_tokens
        ),
        (2, "better", 0.75, 200)
    );
}

#[test]
fn failures_skips_and_warnings_are_recorded() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Broken")).unwrap();
    recorder.event(&RunEvent::Started("a".into()));
    recorder.event(&RunEvent::Warning {
        node: "a".into(),
        message: "careful".into(),
    });
    recorder.event(&RunEvent::Failed {
        node: "a".into(),
        error: "no budget".into(),
    });
    recorder.event(&RunEvent::Skipped("b".into()));
    let report = RunReport {
        failed: vec![("a".into(), "no budget".into())],
        skipped: vec!["b".into()],
        ..Default::default()
    };
    let record = recorder.finish(Some(&report));
    assert_eq!(record.status, RunStatus::Failed);
    assert_eq!(record.nodes[0].error.as_deref(), Some("no budget"));
    assert_eq!(record.nodes[0].warnings, ["careful"]);
    assert_eq!(record.nodes[1].status, NodeStatus::Skipped);
}

#[test]
fn a_stopped_run_is_cancelled_and_keeps_what_was_spent() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Long")).unwrap();
    recorder.event(&RunEvent::Started("a".into()));
    recorder.event(&finished("a", "done part", 0.1));
    recorder.event(&RunEvent::Started("b".into()));
    let record = recorder.finish(None);
    assert_eq!(record.status, RunStatus::Cancelled);
    assert_eq!(record.cost_usd, 0.1);
}

#[test]
fn newest_runs_come_first() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    history.start(new_run("first")).unwrap().finish(None);
    sleep(Duration::from_millis(5));
    history.start(new_run("second")).unwrap().finish(None);
    let names: Vec<String> = history.list().into_iter().map(|r| r.flow).collect();
    assert_eq!(names, ["second", "first"]);
}

#[test]
fn an_id_cannot_point_outside_the_history() {
    let data = tempfile::tempdir().unwrap();
    fs::write(data.path().join("secret.json"), "{}").unwrap();
    let history = History::new(data.path());
    for id in ["../secret", "..", "a/b", "C:x", ""] {
        let error = history.load(id).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput, "{id}");
    }
}

#[test]
fn only_the_latest_runs_are_kept_and_other_files_are_left_alone() {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("history");
    fs::create_dir_all(&dir).unwrap();
    for n in 0..flow_app::KEPT_RUNS {
        fs::write(dir.join(format!("{n:013}-abcdef01.json")), "{}").unwrap();
    }
    fs::write(dir.join("notes.json"), "{}").unwrap();
    let history = History::new(data.path());
    history.start(new_run("new")).unwrap();

    assert!(!dir.join("0000000000000-abcdef01.json").exists());
    assert!(dir.join("0000000000001-abcdef01.json").exists());
    assert!(dir.join("notes.json").exists());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), flow_app::KEPT_RUNS + 1);
}

#[test]
fn a_run_that_could_not_start_says_why() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let recorder = history.start(new_run("Never ran")).unwrap();
    let record = recorder.fail("claude is not installed");
    assert_eq!(record.status, RunStatus::Failed);
    assert_eq!(
        history.load(&record.id).unwrap().error.as_deref(),
        Some("claude is not installed")
    );
}

#[test]
fn a_run_that_is_dropped_is_marked_cancelled() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    drop(history.start(new_run("Stopped")).unwrap());
    let listed = history.list();
    assert_eq!(listed[0].status, RunStatus::Cancelled);
    assert!(listed[0].finished.is_some());
}

#[test]
fn clearing_forgets_every_run() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    history.start(new_run("a")).unwrap().finish(None);
    history.start(new_run("b")).unwrap().finish(None);
    std::fs::write(data.path().join("history/notes.txt"), "mine").unwrap();

    history.clear().unwrap();

    assert!(history.list().is_empty());
    // Only runs are removed, not whatever else was put there.
    assert!(data.path().join("history/notes.txt").exists());
}

#[test]
fn clearing_a_history_that_never_was_is_not_an_error() {
    let data = tempfile::tempdir().unwrap();
    History::new(data.path()).clear().unwrap();
}

#[test]
fn a_run_remembers_which_file_it_came_from() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let run = NewRun {
        source: Some("flows/ideas.md".into()),
        ..new_run("Ideas")
    };
    let id = history.start(run).unwrap().finish(None).id;

    assert_eq!(
        history.load(&id).unwrap().source.as_deref(),
        Some("flows/ideas.md")
    );
    assert_eq!(history.list()[0].source.as_deref(), Some("flows/ideas.md"));
}

#[test]
fn a_run_keeps_the_flow_it_ran() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let run = NewRun {
        text: Some("the flow".into()),
        ..new_run("Ideas")
    };
    let id = history.start(run).unwrap().finish(None).id;

    assert_eq!(history.load(&id).unwrap().text.as_deref(), Some("the flow"));
    // The list is for finding a run, so it does not carry every flow.
    assert_eq!(history.list()[0].text, None);
}

#[test]
fn a_record_written_before_files_were_remembered_still_loads() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let id = history.start(new_run("Old")).unwrap().finish(None).id;
    let file = data.path().join("history").join(format!("{id}.json"));
    let mut record: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    record.as_object_mut().unwrap().remove("source");
    fs::write(&file, record.to_string()).unwrap();

    assert_eq!(history.load(&id).unwrap().source, None);
}

fn one_finished(history: &History, flow: &str) -> String {
    let recorder = history.start(new_run(flow)).unwrap();
    let id = recorder.id().to_string();
    recorder.finish(Some(&RunReport::default()));
    // Ids start with the time, so two runs a millisecond apart still differ.
    sleep(Duration::from_millis(3));
    id
}

#[test]
fn a_run_can_be_given_a_name_and_a_note() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let id = one_finished(&history, "Ideas");
    assert_eq!(history.list()[0].title, None);

    let edited = history
        .edit(
            &id,
            Some("Friday draft".into()),
            Some("Use this one".into()),
        )
        .unwrap();
    assert_eq!(edited.title.as_deref(), Some("Friday draft"));
    assert_eq!(edited.note.as_deref(), Some("Use this one"));

    // It stays, in the list and when opened, and the run itself is untouched.
    assert_eq!(history.list()[0].title.as_deref(), Some("Friday draft"));
    let record = history.load(&id).unwrap();
    assert_eq!(record.note.as_deref(), Some("Use this one"));
    assert_eq!(record.flow, "Ideas");
    assert_eq!(record.status, RunStatus::Succeeded);
}

#[test]
fn blank_words_take_a_name_away() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let id = one_finished(&history, "Ideas");
    history
        .edit(&id, Some("x".into()), Some("y".into()))
        .unwrap();
    let cleared = history.edit(&id, Some("   ".into()), None).unwrap();
    assert_eq!((cleared.title, cleared.note), (None, None));
}

#[test]
fn a_name_is_kept_short() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let id = one_finished(&history, "Ideas");
    let edited = history
        .edit(&id, Some("x".repeat(500)), Some("y".repeat(5000)))
        .unwrap();
    assert!(edited.title.unwrap().chars().count() <= 120);
    assert!(edited.note.unwrap().chars().count() <= 2000);
}

#[test]
fn only_the_ids_asked_for_are_deleted() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let a = one_finished(&history, "A");
    let b = one_finished(&history, "B");
    let c = one_finished(&history, "C");
    assert_eq!(history.delete(&[a.clone(), c.clone()]).unwrap(), 2);
    let left: Vec<String> = history.list().into_iter().map(|r| r.id).collect();
    assert_eq!(left, vec![b]);
    // What is gone is not an error the second time.
    assert_eq!(history.delete(&[a, c]).unwrap(), 0);
}

#[test]
fn a_run_that_is_still_going_cannot_be_deleted() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let running = history.start(new_run("Busy")).unwrap();
    let id = running.id().to_string();
    let error = history.delete(std::slice::from_ref(&id)).unwrap_err();
    assert!(error.to_string().contains("still running"), "{error}");
    assert_eq!(history.list().len(), 1);
    drop(running);
}

#[test]
fn an_id_cannot_reach_other_files_through_edit_or_delete() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    one_finished(&history, "A");
    let outside = data.path().join("keep.json");
    fs::write(&outside, "{}").unwrap();
    assert!(history.edit("../keep", Some("x".into()), None).is_err());
    assert!(history.delete(&["../keep".to_string()]).is_err());
    assert!(outside.exists());
    assert_eq!(history.list().len(), 1);
}

#[test]
fn an_old_record_without_a_name_still_loads() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let id = one_finished(&history, "Old");
    let file = data.path().join("history").join(format!("{id}.json"));
    let mut json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("title");
    json.as_object_mut().unwrap().remove("note");
    fs::write(&file, json.to_string()).unwrap();
    let record = history.load(&id).unwrap();
    assert_eq!((record.title, record.note), (None, None));
}

#[test]
fn a_run_that_began_long_ago_and_never_said_it_ended_can_be_deleted() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let recorder = history.start(new_run("Crashed")).unwrap();
    let id = recorder.id().to_string();
    let file = data.path().join("history").join(format!("{id}.json"));
    let mut json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    json["started"] = serde_json::json!(1);
    fs::write(&file, json.to_string()).unwrap();
    std::mem::forget(recorder);
    assert_eq!(history.delete(&[id]).unwrap(), 1);
}

#[test]
fn helpers_are_kept_with_their_task_and_answer() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Helped")).unwrap();
    let news = |id: &str, news| RunEvent::Helper {
        node: "a".into(),
        id: id.into(),
        news,
    };
    let ended = |answer: &str| HelperNews::Ended {
        ok: true,
        answer: answer.into(),
    };

    recorder.event(&RunEvent::Started("a".into()));
    recorder.event(&news(
        "h1",
        HelperNews::Started {
            name: "Look".into(),
            task: "look around".into(),
        },
    ));
    recorder.event(&news(
        "h1",
        HelperNews::Doing {
            doing: "Reading".into(),
        },
    ));
    recorder.event(&news("h1", ended("in short")));
    // The fuller answer comes second, and an empty one does not wipe it.
    recorder.event(&news("h1", ended("the whole answer")));
    recorder.event(&news("h1", ended("")));
    // Something that never started is not a helper.
    recorder.event(&news("other", ended("x")));
    recorder.event(&finished("a", "done", 0.1));
    let id = recorder.finish(Some(&RunReport::default())).id;

    assert_eq!(
        history.load(&id).unwrap().nodes[0].helpers,
        [HelperRecord {
            id: "h1".into(),
            name: "Look".into(),
            task: "look around".into(),
            ok: Some(true),
            answer: "the whole answer".into(),
        }]
    );
}

#[test]
fn what_a_step_was_given_is_kept_for_its_last_round() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Given")).unwrap();
    let given = |text: &str| RunEvent::Given {
        node: "a".into(),
        text: text.into(),
    };
    for round in ["first", "second"] {
        recorder.event(&RunEvent::Started("a".into()));
        recorder.event(&given(&format!("{round} task")));
        // A step that asks Claude twice keeps what it asked first.
        recorder.event(&given("and then this"));
        recorder.event(&finished("a", "done", 0.1));
    }
    let id = recorder.finish(Some(&RunReport::default())).id;

    assert_eq!(history.load(&id).unwrap().nodes[0].given, "second task");
}

#[test]
fn a_finished_step_is_remembered_for_running_again() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Again")).unwrap();
    let print = |node: &str, fingerprint: &str| RunEvent::Fingerprint {
        node: node.into(),
        fingerprint: fingerprint.into(),
        parts: BTreeMap::from([("w".to_string(), "part".to_string())]),
    };

    recorder.event(&RunEvent::Started("a".into()));
    recorder.event(&print("a", "aaa"));
    recorder.event(&finished("a", "made", 0.1));
    recorder.event(&RunEvent::Kept("k".into()));
    recorder.event(&print("k", "kkk"));
    recorder.event(&finished("k", "from before", 0.0));
    recorder.event(&RunEvent::Started("f".into()));
    recorder.event(&RunEvent::Failed {
        node: "f".into(),
        error: "no".into(),
    });
    let id = recorder.finish(None).id;

    let record = history.load(&id).unwrap();
    assert!(!record.nodes[0].kept && record.nodes[1].kept);
    let ready = record.ready();
    assert_eq!(ready.keys().collect::<Vec<_>>(), ["a", "k"]);
    assert_eq!(
        (ready["a"].fingerprint.as_str(), ready["a"].output.as_str()),
        ("aaa", "made")
    );
    assert_eq!(ready["k"].parts["w"], "part");
}

#[test]
fn a_run_at_a_limit_is_paused_and_remembers_the_conversation() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Ideas")).unwrap();
    let id = recorder.id().to_string();
    recorder.event(&RunEvent::Started("a".into()));
    recorder.event(&RunEvent::Session {
        node: "a".into(),
        id: "s-1".into(),
    });
    recorder.event(&RunEvent::Paused {
        node: "a".into(),
        resets_at: Some(1_900_000_000),
        reason: "You've hit your limit".into(),
        spend: None,
        why: Why::Limit,
    });
    let record = history.load(&id).unwrap();
    assert_eq!(record.status, RunStatus::Paused);
    let node = &record.nodes[0];
    assert_eq!(node.session, "s-1");
    let limit = node.limit.as_ref().unwrap();
    assert_eq!(limit.resets_at, Some(1_900_000_000));
    assert!(limit.reason.contains("hit your limit"));

    // A paused run is still going: it cannot be deleted or renamed.
    assert!(history.delete(std::slice::from_ref(&id)).is_err());

    recorder.event(&RunEvent::Resumed { node: "a".into() });
    let record = history.load(&id).unwrap();
    assert_eq!(record.status, RunStatus::Running);
    assert!(record.nodes[0].limit.is_none());
    assert_eq!(record.nodes[0].session, "s-1");
}

#[test]
fn a_step_stopped_at_a_limit_can_be_gone_on_with_later() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Ideas")).unwrap();
    let id = recorder.id().to_string();
    for event in [
        RunEvent::Started("a".into()),
        RunEvent::Session {
            node: "a".into(),
            id: "s-a".into(),
        },
        finished("a", "one", 0.1),
        RunEvent::Started("b".into()),
        RunEvent::Session {
            node: "b".into(),
            id: "s-b".into(),
        },
        RunEvent::Paused {
            node: "b".into(),
            resets_at: None,
            reason: "limit".into(),
            spend: None,
            why: Why::Limit,
        },
        RunEvent::Failed {
            node: "b".into(),
            error: "stopped by a limit: limit".into(),
        },
    ] {
        recorder.event(&event);
    }
    let report = RunReport {
        failed: vec![("b".into(), "stopped by a limit".into())],
        ..Default::default()
    };
    recorder.finish(Some(&report));

    let record = history.load(&id).unwrap();
    assert_eq!(record.status, RunStatus::Failed);
    // Only the step that was cut off has a conversation to go back to.
    assert_eq!(
        record.sessions(),
        BTreeMap::from([("b".to_string(), "s-b".to_string())])
    );
}

#[test]
fn a_paused_run_that_is_dropped_is_marked_cancelled() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Ideas")).unwrap();
    recorder.event(&RunEvent::Started("a".into()));
    recorder.event(&RunEvent::Paused {
        node: "a".into(),
        resets_at: None,
        reason: "limit".into(),
        spend: None,
        why: Why::Limit,
    });
    drop(recorder);
    assert_eq!(history.list()[0].status, RunStatus::Cancelled);
}

#[test]
fn a_step_that_was_left_out_is_kept_as_failed_in_a_run_that_succeeded() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Spared")).unwrap();
    recorder.event(&RunEvent::Started("a".into()));
    recorder.event(&RunEvent::LeftOut {
        node: "a".into(),
        error: "it broke".into(),
    });
    let report = RunReport {
        left_out: vec![("a".into(), "it broke".into())],
        ..Default::default()
    };
    let record = recorder.finish(Some(&report));
    assert_eq!(record.status, RunStatus::Succeeded);
    assert_eq!(record.nodes[0].status, NodeStatus::Failed);
    assert_eq!(record.nodes[0].error.as_deref(), Some("it broke"));
}

#[test]
fn each_step_keeps_its_model_and_when_it_ran() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Timed")).unwrap();
    recorder.event(&RunEvent::Started("a".into()));
    recorder.event(&RunEvent::Model {
        node: "a".into(),
        model: Some("haiku".into()),
    });
    sleep(Duration::from_millis(30));
    recorder.event(&finished("a", "x", 0.1));
    // A loop says its rounds instead of that it started.
    recorder.event(&RunEvent::Progress {
        node: "again".into(),
        message: "round 1".into(),
    });
    recorder.event(&finished("again", "y", 0.0));
    recorder.event(&RunEvent::Kept("old".into()));
    recorder.event(&finished("old", "z", 0.0));
    let id = recorder.finish(Some(&RunReport::default())).id;

    let record = history.load(&id).unwrap();
    let step = |id: &str| record.nodes.iter().find(|n| n.id == id).unwrap();
    assert_eq!(step("a").model.as_deref(), Some("haiku"));
    let (began, ended) = (step("a").started_ms.unwrap(), step("a").ended_ms.unwrap());
    assert!(ended >= began + 20, "{began} {ended}");
    assert!(step("again").started_ms.is_some() && step("again").ended_ms.is_some());
    // A step taken from an earlier run did not run now.
    assert_eq!((step("old").started_ms, step("old").ended_ms), (None, None));
}

#[test]
fn a_step_cut_off_by_a_stop_still_has_an_end() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Stopped")).unwrap();
    recorder.event(&RunEvent::Started("a".into()));
    let id = recorder.finish(None).id;

    let record = history.load(&id).unwrap();

    assert!(record.nodes[0].ended_ms >= record.nodes[0].started_ms);
    assert!(record.nodes[0].ended_ms.is_some());
}

#[test]
fn agent_history_keeps_switch_and_progress_in_order() {
    let data = tempfile::tempdir().unwrap();
    let history = History::new(data.path());
    let mut recorder = history.start(new_run("Discovery Council")).unwrap();
    recorder.event(&RunEvent::Started("research".into()));
    for model in ["codex:first", "openrouter:next"] {
        recorder.event(&RunEvent::Model {
            node: "research".into(),
            model: Some(model.into()),
        });
    }
    recorder.event(&finished("research", "done", 0.01));
    let id = recorder.finish(Some(&RunReport::default())).id;
    let run = history.load(&id).unwrap();
    let labels: Vec<_> = run.nodes[0]
        .activity
        .iter()
        .map(|a| a.label.as_str())
        .collect();
    assert_eq!(
        labels,
        [
            "Started",
            "Using codex:first",
            "Using openrouter:next",
            "Completed"
        ]
    );
}
