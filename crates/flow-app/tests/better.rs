//! "Make it better": smaller models are tried on what the steps were given in good runs.

use std::path::Path;
use std::sync::Mutex;

use flow_app::better::{look, try_out};
use flow_app::{History, NewRun, Settings, Trigger};
use flow_core::{parse, Flow};
use flow_runner::{
    ClaudeEvent, ClaudeRequest, Engine, EngineError, NodeResult, RunEvent, RunReport,
};
use serde_json::json;
use tokio::sync::mpsc::UnboundedSender;

/// The small model writes the same for `plain` jobs and something else for all others, and the
/// judge finds what is written differently worse.
#[derive(Default)]
struct Models(Mutex<Vec<ClaudeRequest>>);

impl Engine for Models {
    async fn run(
        &self,
        req: ClaudeRequest,
        _events: UnboundedSender<ClaudeEvent>,
    ) -> Result<NodeResult, EngineError> {
        self.0.lock().unwrap().push(req.clone());
        let judge = req.json_schema.is_some();
        // The good answer stands first or second, and the judge is told neither.
        let good_first = req.prompt.find("good:") < req.prompt.find("poor:");
        let better = if good_first { "first" } else { "second" };
        Ok(NodeResult {
            text: match req.prompt.contains("plain") {
                true => "good: a word\n\nCHECK PASSED".into(),
                false => "poor: a word".into(),
            },
            structured: judge.then(|| json!({ "better": better, "why": "It lacks the prices." })),
            cost_usd: 0.01,
            ..Default::default()
        })
    }
}

const FLOW: &str = "---\nflowagent: 1\nname: Kites\npermissions: [Read]\n---\n```flow\nnodes:\n  \
  - { id: sort, type: agent, model: opus, prompt: \"sort {{inputs.x}}\", check: \"all there\" }\n  \
  - { id: write, type: agent, model: sonnet, prompt: \"write {{sort.output}}\" }\n  \
  - { id: files, type: agent, model: opus, prompt: \"read the files\" }\n  \
  - { id: skilled, type: agent, model: opus, prompt: \"x\", skills: [s] }\n  \
  - { id: small, type: agent, model: haiku, effort: low, prompt: \"x\" }\n  \
  - { id: new, type: agent, model: opus, prompt: \"x\" }\nedges: []\n```\n";

fn flow() -> Flow {
    parse(FLOW).unwrap()
}

/// A run of the flow in which each step was given and wrote this.
fn ran(data: &Path, text: &str, went_well: bool, steps: &[(&str, &str, bool)]) {
    let mut kept = History::new(data)
        .start(NewRun {
            flow: "Kites".into(),
            workdir: data.into(),
            inputs: Default::default(),
            trigger: Trigger::Manual,
            source: None,
            text: Some(text.into()),
            user_settings: false,
        })
        .unwrap();
    for (id, given, acts) in steps {
        let node = id.to_string();
        kept.event(&RunEvent::Started(node.clone()));
        kept.event(&RunEvent::Given {
            node: node.clone(),
            text: given.to_string(),
        });
        if *acts {
            kept.event(&RunEvent::Doing {
                node: node.clone(),
                doing: "Reading notes.txt".into(),
            });
        }
        kept.event(&RunEvent::Finished {
            node,
            cost_usd: 0.1,
            input_tokens: 1000,
            output_tokens: 100,
            output: "good: a word".into(),
        });
    }
    let mut report = RunReport::default();
    if !went_well {
        report.failed.push(("sort".into(), "no".into()));
    }
    kept.finish(Some(&report));
}

#[test]
fn it_looks_which_steps_a_smaller_model_could_do_and_says_what_the_trying_costs() {
    let data = tempfile::tempdir().unwrap();
    let nothing = look(&flow(), &History::new(data.path()), &Settings::default());
    assert_eq!((nothing.runs, nothing.steps.len()), (0, 0));

    let all = [
        ("sort", "sort plain", false),
        ("write", "write a word", false),
        ("files", "read the files", true),
        ("skilled", "x", false),
        ("small", "x", false),
    ];
    // What went wrong, and what the step was before it was changed, teaches nothing.
    ran(data.path(), FLOW, false, &all);
    let before = FLOW.replace("sort {{inputs.x}}", "count {{inputs.x}}");
    ran(data.path(), &before, true, &[("sort", "count", false)]);
    for _ in 0..4 {
        ran(data.path(), FLOW, true, &all);
    }

    let look = look(&flow(), &History::new(data.path()), &Settings::default());
    let steps: Vec<_> = look
        .steps
        .iter()
        .map(|s| (s.step.as_str(), s.to.as_str(), s.effort.as_deref(), s.of))
        .collect();
    assert_eq!(
        steps,
        [
            ("sort", "haiku", Some("low"), 3),
            ("write", "haiku", Some("low"), 3)
        ]
    );
    // At most what the steps cost then, once to try and once to compare.
    assert!((look.cost_usd - 1.2).abs() < 1e-9, "{}", look.cost_usd);
    let why = |step: &str| &look.left.iter().find(|l| l.step == step).unwrap().why;
    assert!(why("files").contains("tools"), "{}", why("files"));
    assert!(why("skilled").contains("skill"), "{}", why("skilled"));
    assert!(why("small").contains("small"), "{}", why("small"));
    assert!(why("new").contains("good run"), "{}", why("new"));
}

#[test]
fn a_run_from_before_it_was_kept_whether_a_step_used_tools_asks_for_a_new_one() {
    let data = tempfile::tempdir().unwrap();
    ran(data.path(), FLOW, true, &[("sort", "sort plain", false)]);
    for file in std::fs::read_dir(data.path().join("history")).unwrap() {
        let path = file.unwrap().path();
        let mut run: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        run["nodes"][0].as_object_mut().unwrap().remove("acted");
        std::fs::write(&path, run.to_string()).unwrap();
    }
    let why = |text: &str| {
        let flow = parse(text).unwrap();
        let look = look(&flow, &History::new(data.path()), &Settings::default());
        look.left
            .into_iter()
            .find(|l| l.step == "sort")
            .map(|l| l.why)
    };
    assert!(why(FLOW).unwrap().contains("once more"));
}

#[tokio::test]
async fn only_what_was_as_good_each_time_is_offered_and_nothing_is_done_with_tools() {
    let data = tempfile::tempdir().unwrap();
    for _ in 0..3 {
        let steps = [
            ("sort", "sort plain, then say CHECK PASSED", false),
            ("write", "write a word", false),
        ];
        ran(data.path(), FLOW, true, &steps);
    }
    let look = look(&flow(), &History::new(data.path()), &Settings::default());
    let models = Models::default();
    let tried = try_out(&look, &models, data.path(), &|_| {}).await;

    let of = |step: &str| tried.iter().find(|t| t.step == step).unwrap();
    let sort = of("sort");
    assert!(sort.better && (sort.good, sort.of) == (3, 3), "{sort:?}");
    assert!((sort.before_usd - 0.3).abs() < 1e-9 && (sort.after_usd - 0.03).abs() < 1e-9);
    // One that is worse once is not tried again.
    let write = of("write");
    assert!(
        !write.better && (write.good, write.of) == (0, 1),
        "{write:?}"
    );
    assert_eq!(write.why.as_deref(), Some("It lacks the prices."));

    let asked = models.0.lock().unwrap();
    assert!(asked
        .iter()
        .all(|r| r.permissions.is_empty() && r.mcp_config.is_none()));
    // The step's own model compares, and the same words need no judge.
    let judges: Vec<_> = asked.iter().filter(|r| r.json_schema.is_some()).collect();
    assert_eq!(judges.len(), 1);
    assert_eq!(judges[0].model.as_deref(), Some("sonnet"));
}
