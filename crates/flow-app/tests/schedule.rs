use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use flow_app::chooser::{Candidate, Pays};
use flow_app::{
    cron_line, crontab_with, crontab_without, launch_agent, run_scheduled_standing_by,
    run_scheduled_with, task_xml, History, Job, Library, NewSchedule, Others, RunStatus, Scheduler,
    Schedules, Trigger, When,
};
use flow_runner::{split_model, ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Default)]
struct Fake {
    installed: Mutex<Vec<(Job, When)>>,
    removed: Mutex<Vec<String>>,
    fail: bool,
}

impl Scheduler for Fake {
    fn install(&self, job: &Job, when: &When, _folder: &Path) -> io::Result<()> {
        if self.fail {
            return Err(io::Error::other("the scheduler said no"));
        }
        self.installed
            .lock()
            .unwrap()
            .push((job.clone(), when.clone()));
        Ok(())
    }

    fn remove(&self, id: &str) -> io::Result<()> {
        self.removed.lock().unwrap().push(id.into());
        Ok(())
    }
}

struct Echo;

impl Engine for Echo {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        Ok(NodeResult {
            subtype: "success".into(),
            text: format!("out:{}", req.prompt),
            cost_usd: 0.25,
            ..Default::default()
        })
    }
}

fn flow(extra: &str, graph: &str) -> String {
    format!("---\nflowagent: 1\nname: Morning news\n{extra}---\n```flow\n{graph}\n```\n")
}

fn plain() -> String {
    flow(
        "inputs: { topic: { required: true } }\n",
        "nodes: [{id: a, type: agent, prompt: 'news about {{inputs.topic}}'}]",
    )
}

fn new_schedule(text: String, workdir: &Path) -> NewSchedule {
    NewSchedule {
        flow_text: text,
        when: When::daily("09:00").unwrap(),
        workdir: workdir.into(),
        inputs: BTreeMap::from([("topic".to_string(), "tea".to_string())]),
        auto_approve: false,
        user_settings: false,
        claude: None,
    }
}

#[test]
fn when_reads_the_usual_ways_of_saying_it() {
    let said = |when: When| when.to_string();
    assert_eq!(said(When::daily("9:05").unwrap()), "every day at 09:05");
    assert_eq!(
        said(When::weekly("Mon@18:30").unwrap()),
        "every Monday at 18:30"
    );
    assert_eq!(said(When::every_hours(1).unwrap()), "every hour");
    assert_eq!(said(When::every_hours(6).unwrap()), "every 6 hours");
    for bad in ["24:00", "12:60", "9", "ab:cd", "", "-1:00", "+9:00"] {
        assert!(When::daily(bad).is_err(), "{bad}");
    }
    for bad in ["funday@10:00", "mon", "mon@25:00"] {
        assert!(When::weekly(bad).is_err(), "{bad}");
    }
    for bad in [0, 5, 7, 24, 48] {
        assert!(When::every_hours(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_schedule_read_back_from_json_is_checked_too() {
    for bad in [
        r#"{"every":"day","hour":99,"minute":0}"#,
        r#"{"every":"week","day":7,"hour":1,"minute":0}"#,
        r#"{"every":"hours","hours":5}"#,
    ] {
        let when: When = serde_json::from_str(bad).unwrap();
        assert!(when.check().is_err(), "{bad}");
    }
}

#[test]
fn adding_copies_the_flow_and_installs_a_task() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let schedules = Schedules::new(data.path());
    let added = schedules
        .add(
            new_schedule(plain(), work.path()),
            Path::new("fa.exe"),
            &fake,
        )
        .unwrap();

    assert_eq!(added.flow, "Morning news");
    assert_eq!(
        fs::read_to_string(schedules.flow_file(&added.id)).unwrap(),
        plain()
    );
    assert_eq!(schedules.list().len(), 1);
    assert_eq!(schedules.load(&added.id).unwrap().inputs["topic"], "tea");

    let installed = fake.installed.lock().unwrap();
    let job = &installed[0].0;
    assert_eq!(job.program, PathBuf::from("fa.exe"));
    assert_eq!(
        job.args,
        [
            "schedule",
            "run",
            added.id.as_str(),
            "--data",
            &data.path().display().to_string()
        ]
    );
}

#[test]
fn a_flow_that_could_not_run_unattended_is_refused() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let schedules = Schedules::new(data.path());

    let checkpoint = flow("", "nodes: [{id: stop, type: checkpoint}]");
    let mut new = new_schedule(checkpoint, work.path());
    new.inputs.clear();
    let error = schedules.add(new, Path::new("fa"), &fake).unwrap_err();
    assert!(error.to_string().contains("checkpoint"), "{error}");

    let mut new = new_schedule(plain(), work.path());
    new.inputs.clear();
    let error = schedules.add(new, Path::new("fa"), &fake).unwrap_err();
    assert!(error.to_string().contains("topic"), "{error}");

    let mut new = new_schedule(plain(), work.path());
    new.workdir = work.path().join("gone");
    assert!(schedules.add(new, Path::new("fa"), &fake).is_err());

    assert!(schedules.list().is_empty());
    assert!(fake.installed.lock().unwrap().is_empty());
}

#[test]
fn a_task_that_cannot_be_installed_leaves_nothing_behind() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let fake = Fake {
        fail: true,
        ..Default::default()
    };
    let schedules = Schedules::new(data.path());
    let error = schedules
        .add(new_schedule(plain(), work.path()), Path::new("fa"), &fake)
        .unwrap_err();
    assert!(error.to_string().contains("said no"), "{error}");
    assert!(schedules.list().is_empty());
}

#[test]
fn removing_uninstalls_and_forgets() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let schedules = Schedules::new(data.path());
    let added = schedules
        .add(new_schedule(plain(), work.path()), Path::new("fa"), &fake)
        .unwrap();
    schedules.remove(&added.id, &fake).unwrap();
    assert!(schedules.list().is_empty());
    assert_eq!(*fake.removed.lock().unwrap(), [added.id]);
}

#[test]
fn a_schedule_id_cannot_point_outside() {
    let data = tempfile::tempdir().unwrap();
    let fake = Fake::default();
    let schedules = Schedules::new(data.path());
    for id in ["..", "../history", "fa-", "fa-12345678/..", "x"] {
        assert!(schedules.remove(id, &fake).is_err(), "{id}");
        assert!(schedules.load(id).is_err(), "{id}");
    }
    assert!(fake.removed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_scheduled_run_is_recorded() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let added = Schedules::new(data.path())
        .add(
            new_schedule(plain(), work.path()),
            Path::new("fa"),
            &Fake::default(),
        )
        .unwrap();

    let record = run_scheduled_with(data.path(), &added.id, Arc::new(Echo))
        .await
        .unwrap();
    assert_eq!(record.status, RunStatus::Succeeded);
    assert_eq!(record.trigger, Trigger::Scheduled);
    assert_eq!(record.nodes[0].output, "out:news about tea");
    assert_eq!(record.text.as_deref(), Some(plain().as_str()));
    assert_eq!(History::new(data.path()).list().len(), 1);
}

#[tokio::test]
async fn a_scheduled_run_that_cannot_start_says_why() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let skill = work.path().join(".claude/skills/gone-zz");
    fs::create_dir_all(&skill).unwrap();
    fs::write(skill.join("SKILL.md"), "x").unwrap();
    let text = flow(
        "",
        "nodes: [{id: a, type: agent, prompt: x, skills: [gone-zz]}]",
    );
    let mut new = new_schedule(text, work.path());
    new.inputs.clear();
    let added = Schedules::new(data.path())
        .add(new, Path::new("fa"), &Fake::default())
        .unwrap();
    fs::remove_dir_all(&skill).unwrap();

    let record = run_scheduled_with(data.path(), &added.id, Arc::new(Echo))
        .await
        .unwrap();
    assert_eq!(record.status, RunStatus::Failed);
    assert!(record.error.unwrap().contains("gone-zz"));
}

fn job() -> Job {
    Job {
        id: "fa-0123abcd".into(),
        program: r"C:\Program Files\R&D\flowagent.exe".into(),
        args: vec![
            "schedule".into(),
            "run".into(),
            "fa-0123abcd".into(),
            "--data".into(),
            r"C:\Users\a b\data\".into(),
        ],
        env: vec![("PATH".into(), "/usr/bin:/it's/50%".into())],
    }
}

#[test]
fn the_windows_task_runs_on_battery_and_catches_up() {
    let xml = task_xml(&job(), &When::daily("09:00").unwrap());
    for part in [
        "<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>",
        "<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>",
        "<StartWhenAvailable>true</StartWhenAvailable>",
        "<StartBoundary>2026-01-01T09:00:00</StartBoundary>",
        "<DaysInterval>1</DaysInterval>",
        r"<Command>C:\Program Files\R&amp;D\flowagent.exe</Command>",
        r#"<Arguments>schedule run fa-0123abcd --data &quot;C:\Users\a b\data\\&quot;</Arguments>"#,
        "<LogonType>InteractiveToken</LogonType>",
    ] {
        assert!(xml.contains(part), "{part}\n{xml}");
    }
    let weekly = task_xml(&job(), &When::weekly("sun@07:30").unwrap());
    assert!(weekly.contains("<Sunday />"), "{weekly}");
    let hours = task_xml(&job(), &When::every_hours(6).unwrap());
    assert!(hours.contains("<Interval>PT6H</Interval>"), "{hours}");
}

#[test]
fn the_launch_agent_lists_each_argument() {
    let plist = launch_agent(&job(), &When::weekly("mon@09:15").unwrap());
    for part in [
        "<string>dev.flowagent.fa-0123abcd</string>",
        r"<string>C:\Program Files\R&amp;D\flowagent.exe</string>",
        "<string>--data</string>",
        "<key>Weekday</key><integer>1</integer>",
        "<key>Hour</key><integer>9</integer>",
        "<key>Minute</key><integer>15</integer>",
        "<key>PATH</key><string>/usr/bin:/it&apos;s/50%</string>",
    ] {
        assert!(plist.contains(part), "{part}\n{plist}");
    }
    let hours = launch_agent(&job(), &When::every_hours(6).unwrap());
    assert_eq!(hours.matches("<key>Hour</key>").count(), 4, "{hours}");
}

#[test]
fn the_crontab_line_is_quoted_and_marked() {
    let line = cron_line(&job(), &When::weekly("mon@09:15").unwrap());
    assert!(line.starts_with("15 9 * * 1 "), "{line}");
    assert!(line.contains(r"PATH='/usr/bin:/it'\''s/50\%' "), "{line}");
    assert!(line.contains(r"'C:\Program Files\R&D\flowagent.exe' 'schedule'"));
    assert!(line.ends_with("# flowagent:fa-0123abcd"), "{line}");
    assert!(!line.contains('\n'));
    let hours = cron_line(&job(), &When::every_hours(6).unwrap());
    assert!(hours.starts_with("0 */6 * * * "), "{hours}");
    let hourly = cron_line(&job(), &When::every_hours(1).unwrap());
    assert!(hourly.starts_with("0 * * * * "), "{hourly}");
}

#[test]
fn only_our_own_crontab_line_is_touched() {
    let theirs = "# my jobs\n0 0 * * * backup\n";
    let added = crontab_with(theirs, "1 1 * * * x # flowagent:fa-1", "fa-1");
    assert_eq!(added, format!("{theirs}1 1 * * * x # flowagent:fa-1\n"));
    let again = crontab_with(&added, "2 2 * * * x # flowagent:fa-1", "fa-1");
    assert_eq!(again, format!("{theirs}2 2 * * * x # flowagent:fa-1\n"));
    assert_eq!(crontab_without(&again, "fa-1"), theirs);
    assert_eq!(crontab_without(&again, "fa"), again);
}

#[test]
fn a_schedule_keeps_the_called_steps_it_was_made_with() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let inner = work.path().join("inner.md");
    let inner_flow = |prompt: &str| {
        format!("---\nflowagent: 1\nname: Inner\n---\n```flow\nnodes: [{{id: x, type: agent, prompt: '{prompt}'}}]\n```\n")
    };
    fs::write(&inner, inner_flow("the first words")).unwrap();
    Library::new(data.path()).record(&inner).unwrap();
    let outer = flow(
        "",
        "nodes: [{id: call, type: flow, calls: Inner, body: {nodes: []}}]",
    );
    let schedules = Schedules::new(data.path());
    let mut new = new_schedule(outer, work.path());
    new.inputs.clear();
    let added = schedules
        .add(new, Path::new("fa"), &Fake::default())
        .unwrap();

    fs::write(&inner, inner_flow("other words")).unwrap();

    let kept = fs::read_to_string(schedules.flow_file(&added.id)).unwrap();
    assert!(kept.contains("the first words"), "{kept}");
}

/// Every model but `works` is at its limit, for longer than anyone will wait.
struct Limited {
    works: &'static str,
}

impl Engine for Limited {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        let model = req.model.unwrap_or_default();
        let is_error = model != self.works;
        Ok(NodeResult {
            subtype: "success".into(),
            is_error,
            text: match is_error {
                true => "You've hit your limit|9999999999".into(),
                false if req.prompt.starts_with("Connectivity test.") => {
                    assert!(
                        req.permissions.is_empty()
                            && req.skills.is_empty()
                            && req.mcp_config.is_none()
                    );
                    assert!(std::fs::read_dir(req.cwd).unwrap().next().is_none());
                    "NOON_OK".into()
                }
                false => format!("out:{model}"),
            },
            ..Default::default()
        })
    }
}

fn standing_by(model: &str, pays: Pays) -> Others {
    let one = Candidate {
        model: model.to_string(),
        provider: split_model(Some(model)).provider,
        name: model.to_string(),
        pays,
        tools: Some(true),
        context: None,
        price: None,
    };
    Arc::new(move || {
        let list = vec![one.clone()];
        Box::pin(async move { list })
    })
}

#[tokio::test]
async fn a_scheduled_run_at_its_limit_moves_to_a_free_model_and_never_to_a_paid_one() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let added = Schedules::new(data.path())
        .add(
            new_schedule(plain(), work.path()),
            Path::new("fa"),
            &Fake::default(),
        )
        .unwrap();
    let free = "openrouter:vendor/free";
    let record = run_scheduled_standing_by(
        data.path(),
        &added.id,
        Arc::new(Limited { works: free }),
        Some(standing_by(free, Pays::Free)),
    )
    .await
    .unwrap();
    assert_eq!(record.status, RunStatus::Succeeded, "{:?}", record.error);
    assert_eq!(record.nodes[0].output, format!("out:{free}"));

    let paid = "openai:mini";
    let record = run_scheduled_standing_by(
        data.path(),
        &added.id,
        Arc::new(Limited { works: paid }),
        Some(standing_by(paid, Pays::PerUse)),
    )
    .await
    .unwrap();
    assert_eq!(
        record.status,
        RunStatus::Failed,
        "nothing is charged unasked"
    );
}
