use std::collections::BTreeMap;

use flow_core::*;

fn flow(graph: &str) -> Flow {
    parse(&format!(
        "---\nflowagent: 1\nname: t\ninputs:\n  topic: {{ type: text }}\n---\n```flow\n{graph}\n```\n"
    ))
    .unwrap()
}

fn errors(graph: &str) -> Vec<ValidationError> {
    validate(&flow(graph)).unwrap_err()
}

#[test]
fn render_is_single_pass() {
    let inputs: BTreeMap<String, String> = [("t".to_string(), "{{a.output}}".to_string())].into();
    let outputs: BTreeMap<String, String> = [("a".to_string(), "SECRET".to_string())].into();
    assert_eq!(
        render("x {{ inputs.t }}", &inputs, &outputs, &Default::default()).unwrap(),
        "x {{a.output}}"
    );
}

#[test]
fn render_unknown_is_error() {
    assert!(render(
        "{{nope.output}}",
        &Default::default(),
        &Default::default(),
        &Default::default()
    )
    .is_err());
}

#[test]
fn other_braces_are_literal_text() {
    let text = "Write {{ user.name }} and {{{x}}} in Vue";
    assert_eq!(
        render(
            text,
            &Default::default(),
            &Default::default(),
            &Default::default()
        )
        .unwrap(),
        text
    );
    assert!(refs(text).is_empty());
    assert_eq!(
        refs("{{inputs.a}} {{ b.output }}"),
        vec![Ref::Input("a".into()), Ref::Output("b".into())]
    );
    assert!(validate(&flow(
        "nodes: [{id: a, type: agent, prompt: 'Vue {{ user.name }}'}]"
    ))
    .is_ok());
}

#[test]
fn near_miss_placeholders_are_errors() {
    for typo in ["{{a.outptu}}", "{{ a }}", "{{topic}}", "{{inputs.}}"] {
        let e = errors(&format!(
            "nodes: [{{id: a, type: agent, prompt: x}}, {{id: b, type: agent, prompt: '{typo}'}}]\nedges: [a -> b]"
        ));
        assert!(
            matches!(e[0], ValidationError::BadTemplate { .. }),
            "{typo}: {e:?}"
        );
    }
}

#[test]
fn rejects_unknown_edge_and_duplicates() {
    let e = errors("nodes: [{id: a, type: agent, prompt: x},{id: a, type: agent, prompt: y},{id: b, type: agent, prompt: z}]\nedges: [a -> b, b -> a, a -> ghost]");
    assert!(e
        .iter()
        .any(|e| matches!(e, ValidationError::DuplicateId(_))));
    assert!(e
        .iter()
        .any(|e| matches!(e, ValidationError::UnknownEdgeEnd(_))));
}

#[test]
fn rejects_cycle_and_names_it() {
    let e = errors("nodes: [{id: a, type: agent, prompt: x},{id: b, type: agent, prompt: y}]\nedges: [a -> b, b -> a]");
    assert!(e.iter().any(|e| matches!(e, ValidationError::Cycle(_))));
    assert!(e[0].to_string().contains("a, b"), "{}", e[0]);
}

#[test]
fn output_ref_must_be_upstream() {
    let e = errors("nodes: [{id: a, type: agent, prompt: '{{b.output}} {{inputs.nope}} {{zz.output}}'},{id: b, type: agent, prompt: y}]\nedges: [a -> b]");
    assert!(e
        .iter()
        .any(|e| matches!(e, ValidationError::NotUpstream { .. })));
    assert!(e
        .iter()
        .any(|e| matches!(e, ValidationError::UnknownInput { .. })));
    assert!(e
        .iter()
        .any(|e| matches!(e, ValidationError::UnknownNodeRef { .. })));
}

#[test]
fn rejects_empty_flow_bad_ids_debates_and_loops() {
    assert_eq!(errors("nodes: []"), vec![ValidationError::EmptyFlow]);
    let e = errors("nodes: [{id: 'a b', type: agent, prompt: x},{id: inputs, type: agent, prompt: x},{id: d, type: debate, participants: [{}]},{id: l, type: loop, max_iterations: 0, until: u, body: {nodes: []}}]");
    let bad_ids = e
        .iter()
        .filter(|e| matches!(e, ValidationError::BadId(_)))
        .count();
    assert_eq!(bad_ids, 2);
    assert!(e.iter().any(|e| matches!(e, ValidationError::BadDebate(_))));
    assert!(e.iter().any(|e| matches!(e, ValidationError::BadLoop(_))));
}

#[test]
fn loop_body_sees_ancestors_of_the_loop_only() {
    let graph = |target: &str| {
        format!(
            "nodes:\n  - {{id: a, type: agent, prompt: x}}\n  - {{id: other, type: agent, prompt: x}}\n  - id: l\n    type: loop\n    max_iterations: 2\n    until: 'good as {{{{y.output}}}}'\n    body:\n      nodes:\n        - {{id: y, type: agent, prompt: '{{{{{target}.output}}}}'}}\nedges: [a -> l]"
        )
    };
    assert!(validate(&flow(&graph("a"))).is_ok());
    assert!(matches!(
        errors(&graph("other"))[0],
        ValidationError::NotUpstream { .. }
    ));
}

#[test]
fn layers_group_parallel_nodes() {
    let f = flow("nodes: [{id: s, type: agent, prompt: x},{id: b, type: agent, prompt: x},{id: c, type: agent, prompt: x},{id: g, type: agent, prompt: x}]\nedges: [s -> b, s -> c, b -> g, c -> g]");
    assert_eq!(
        layers(&f.graph).unwrap(),
        vec![vec!["s"], vec!["b", "c"], vec!["g"]]
    );
}

#[test]
fn budgets_must_be_positive_numbers() {
    for bad in ["-1", "0", ".nan", ".inf"] {
        let in_node = format!("nodes: [{{id: a, type: agent, prompt: x, budget_usd: {bad}}}]");
        assert!(
            matches!(errors(&in_node)[0], ValidationError::BadBudget(_)),
            "{bad}"
        );
        let mut whole = flow("nodes: [{id: a, type: agent, prompt: x}]");
        whole.meta.budget_usd = Some(match bad {
            ".nan" => f64::NAN,
            ".inf" => f64::INFINITY,
            n => n.parse().unwrap(),
        });
        assert!(
            matches!(
                validate(&whole).unwrap_err()[0],
                ValidationError::BadBudget(_)
            ),
            "{bad}"
        );
    }
}

#[test]
fn a_loop_body_can_use_the_last_round_and_its_notes() {
    let graph = "nodes:\n  - id: l\n    type: loop\n    max_iterations: 2\n    until: done\n    body:\n      nodes: [{id: y, type: agent, prompt: 'improve {{l.output}} using {{l.feedback}}'}]\n  - {id: after, type: agent, prompt: '{{l.output}}'}\nedges: [l -> after]";
    assert!(
        validate(&flow(graph)).is_ok(),
        "{:?}",
        validate(&flow(graph))
    );
    let values = [("l".to_string(), "notes".to_string())].into();
    assert_eq!(
        render(
            "{{l.feedback}}",
            &Default::default(),
            &Default::default(),
            &values
        )
        .unwrap(),
        "notes"
    );
    // The notes exist only inside that loop.
    let outside = graph.replace("prompt: '{{l.output}}'", "prompt: '{{l.feedback}}'");
    assert!(matches!(
        errors(&outside)[0],
        ValidationError::NotUpstream { .. }
    ));
}

#[test]
fn splits_merges_and_debates_need_something_to_work_on() {
    let one_branch = "nodes: [{id: s, type: split, mode: divide, prompt: t},{id: a, type: agent, prompt: x}]\nedges: [s -> a]";
    assert!(matches!(
        errors(one_branch)[0],
        ValidationError::BadSplit(_)
    ));
    assert!(matches!(
        errors("nodes: [{id: m, type: merge}]")[0],
        ValidationError::BadMerge(_)
    ));
    let no_topic = "nodes: [{id: d, type: debate, participants: [{}, {}]}]";
    assert!(matches!(errors(no_topic)[0], ValidationError::BadDebate(_)));
}

#[test]
fn rounds_are_limited_so_a_shared_flow_cannot_run_away() {
    let debate =
        "nodes: [{id: d, type: debate, prompt: t, participants: [{}, {}], max_rounds: 21}]";
    assert!(matches!(errors(debate)[0], ValidationError::BadDebate(_)));
    let many = format!(
        "nodes: [{{id: d, type: debate, prompt: t, participants: [{}]}}]",
        ["{}"; 9].join(", ")
    );
    assert!(matches!(errors(&many)[0], ValidationError::BadDebate(_)));
    let lp = "nodes: [{id: l, type: loop, max_iterations: 51, until: u, body: {nodes: [{id: y, type: agent, prompt: x}]}}]";
    assert!(matches!(errors(lp)[0], ValidationError::BadLoop(_)));
}

#[test]
fn nodes_can_only_use_declared_mcp_servers_with_plain_names() {
    let with = |servers: &str, node: &str| {
        let md = format!("---\nflowagent: 1\nname: t\nrequires:\n  mcp: [{servers}]\n---\n```flow\nnodes: [{node}]\n```\n");
        validate(&parse(&md).unwrap())
    };
    let server = "{name: probe, config: {command: node}}";
    assert!(with(server, "{id: a, type: agent, prompt: x, mcp: [probe]}").is_ok());
    let e = with(server, "{id: a, type: agent, prompt: x, mcp: [other]}").unwrap_err();
    assert!(matches!(e[0], ValidationError::UnknownMcp { .. }), "{e:?}");
    let e = with(
        "{name: 'a b', config: {}}",
        "{id: a, type: agent, prompt: x}",
    )
    .unwrap_err();
    assert!(matches!(e[0], ValidationError::BadMcp(_)), "{e:?}");
    let e = with(
        &format!("{server}, {server}"),
        "{id: a, type: agent, prompt: x}",
    )
    .unwrap_err();
    assert!(matches!(e[0], ValidationError::BadMcp(_)), "{e:?}");
}

#[test]
fn skill_names_are_plain_folder_names() {
    for good in ["pdf", "my-skill", "a_b.v2"] {
        assert!(flow_core::is_skill_name(good), "{good}");
    }
    for bad in [
        "", ".", "..", ".git", "a/b", "a\\b", "c:", "con", "NUL.md", "com1", "x.",
    ] {
        assert!(!flow_core::is_skill_name(bad), "{bad:?}");
    }
}

#[test]
fn a_step_with_nothing_to_do_is_reported() {
    assert_eq!(
        errors("nodes: [{id: a, type: agent, prompt: '  '}]"),
        vec![ValidationError::EmptyPrompt("a".into())]
    );
    assert_eq!(
        errors(
            "nodes: [{id: l, type: loop, max_iterations: 2, until: '', body: {nodes: [{id: b, type: agent, prompt: x}]}}]"
        ),
        vec![ValidationError::EmptyGoal("l".into())]
    );
}

#[test]
fn a_flow_step_needs_steps_inside() {
    let e = errors("nodes: [{id: g, type: flow, body: {nodes: []}}]");
    assert!(matches!(e[..], [ValidationError::BadFlowStep(_)]), "{e:?}");
}

#[test]
fn steps_inside_a_flow_step_see_what_came_before_it_only() {
    let graph = |target: &str| {
        format!("nodes:\n  - {{id: a, type: agent, prompt: x}}\n  - {{id: other, type: agent, prompt: x}}\n  - id: g\n    type: flow\n    body:\n      nodes: [{{id: y, type: agent, prompt: '{{{{{target}.output}}}}'}}]\nedges: [a -> g]")
    };
    assert!(validate(&flow(&graph("a"))).is_ok());
    // `other` does not run before it.
    assert!(validate(&flow(&graph("other"))).is_err());
}

#[test]
fn what_is_inside_a_flow_step_stays_inside() {
    // Steps after it read the flow step's result, not its parts.
    let inner = "nodes:\n  - id: g\n    type: flow\n    body:\n      nodes: [{id: y, type: agent, prompt: x}]\n  - {id: after, type: agent, prompt: '{{y.output}}'}\nedges: [g -> after]";
    assert!(validate(&flow(inner)).is_err());
    assert!(validate(&flow(&inner.replace("{{y.output}}", "{{g.output}}"))).is_ok());
}

#[test]
fn ids_stay_different_across_flow_steps() {
    let e = errors("nodes: [{id: y, type: agent, prompt: x}, {id: g, type: flow, body: {nodes: [{id: y, type: agent, prompt: x}]}}]");
    assert!(
        e.iter()
            .any(|e| matches!(e, ValidationError::DuplicateId(_))),
        "{e:?}"
    );
}

#[test]
fn an_old_may_change_is_still_read_and_is_not_written_back() {
    let text = "---\nflowagent: 1\nname: t\n---\n```flow\nnodes: [{id: a, type: agent, prompt: x, may_change: [crm]}]\n```\n";
    let flow = parse(text).unwrap();
    assert!(validate(&flow).is_ok());
    let written = to_markdown(&flow).unwrap();
    assert!(!written.contains("may_change"), "{written}");
    assert!(validate(&parse(&written).unwrap()).is_ok());
}

#[test]
fn a_step_may_have_turn_time_and_tool_limits() {
    let f = flow("nodes: [{id: a, type: agent, prompt: x, max_turns: 12, timeout_minutes: 10, max_tool_calls: 40}]");
    assert!(validate(&f).is_ok(), "{:?}", validate(&f));
}

#[test]
fn step_limits_must_be_above_zero() {
    for field in ["max_turns", "timeout_minutes", "max_tool_calls"] {
        let text = format!("nodes: [{{id: a, type: agent, prompt: x, {field}: 0}}]");
        assert!(
            matches!(errors(&text)[0], ValidationError::BadLimit { .. }),
            "{field}: {:?}",
            errors(&text)
        );
    }
}

#[test]
fn an_output_step_shows_what_feeds_it_or_what_it_says() {
    let fed = "nodes: [{id: a, type: agent, prompt: x},{id: o, type: output, show: image}]\nedges: [a -> o]";
    assert_eq!(validate(&flow(fed)), Ok(()));
    let said = "nodes: [{id: o, type: output, from: '{{inputs.topic}}'}]";
    assert_eq!(validate(&flow(said)), Ok(()));
}

#[test]
fn an_output_step_with_nothing_to_show_is_refused() {
    let alone = "nodes: [{id: o, type: output}]";
    assert!(errors(alone)
        .iter()
        .any(|e| matches!(e, ValidationError::EmptyOutput(id) if id == "o")));
    let blank = "nodes: [{id: o, type: output, from: '   '}]";
    assert!(errors(blank)
        .iter()
        .any(|e| matches!(e, ValidationError::EmptyOutput(_))));
}

#[test]
fn an_output_name_is_a_plain_file_name() {
    for bad in ["../x.png", "a/b.png", "c:\\\\x.png", ".hidden", "''"] {
        let graph = format!(
            "nodes: [{{id: a, type: agent, prompt: x}},{{id: o, type: output, name: {bad}}}]\nedges: [a -> o]"
        );
        assert!(
            errors(&graph)
                .iter()
                .any(|e| matches!(e, ValidationError::BadOutputName(_))),
            "{bad}"
        );
    }
    let good = "nodes: [{id: a, type: agent, prompt: x},{id: o, type: output, name: report.pdf}]\nedges: [a -> o]";
    assert_eq!(validate(&flow(good)), Ok(()));
}

#[test]
fn an_output_step_may_only_use_what_ran_before_it() {
    let graph = "nodes: [{id: o, type: output, from: '{{later.output}}'},{id: later, type: agent, prompt: x}]\nedges: [later -> o]";
    assert_eq!(validate(&flow(graph)), Ok(()));
    let lost = "nodes: [{id: o, type: output, from: '{{nowhere.output}}'}]";
    assert!(!errors(lost).is_empty());
}

/// A call of a flow whose inside is `body`, given `with`, after step `a`.
fn call(with: &str, body: &str) -> String {
    format!(
        "nodes:\n  - {{id: a, type: agent, prompt: x}}\n  - {{id: other, type: agent, prompt: x}}\n  - id: c\n    type: flow\n    calls: Research\n    with: {with}\n    body:\n      nodes: [{body}]\nedges: [a -> c]"
    )
}

#[test]
fn a_call_hands_its_inputs_to_the_steps_inside() {
    let graph = call(
        "{subject: '{{a.output}} and {{inputs.topic}}'}",
        "{id: r, type: agent, prompt: 'study {{inputs.subject}}'}",
    );
    assert!(
        validate(&flow(&graph)).is_ok(),
        "{:?}",
        validate(&flow(&graph))
    );
}

#[test]
fn a_call_sees_only_what_it_is_given() {
    // The flow around has `topic`, but the call was not given it.
    let graph = call(
        "{subject: x}",
        "{id: r, type: agent, prompt: 'study {{inputs.topic}}'}",
    );
    let e = errors(&graph);
    assert!(
        matches!(&e[..], [ValidationError::UnknownInput { input, .. }] if input == "topic"),
        "{e:?}"
    );
    // Nor what ran before it.
    let graph = call(
        "{subject: x}",
        "{id: r, type: agent, prompt: '{{a.output}}'}",
    );
    assert!(validate(&flow(&graph)).is_err());
}

#[test]
fn what_a_call_is_given_is_checked_where_it_is_written() {
    // `other` does not run before the call, and `nope` is no input of the flow around.
    assert!(validate(&flow(&call(
        "{subject: '{{other.output}}'}",
        "{id: r, type: agent, prompt: x}"
    )))
    .is_err());
    assert!(validate(&flow(&call(
        "{subject: '{{inputs.nope}}'}",
        "{id: r, type: agent, prompt: x}"
    )))
    .is_err());
}

#[test]
fn an_input_of_a_call_is_a_plain_name() {
    let e = errors(&call("{'two words': x}", "{id: r, type: agent, prompt: x}"));
    assert!(
        matches!(&e[..], [ValidationError::BadCallInput { .. }]),
        "{e:?}"
    );
}

/// Calls inside one another, `depth` deep.
fn tower(depth: usize) -> String {
    let mut inside = "{id: leaf, type: agent, prompt: x}".to_string();
    for level in (0..depth).rev() {
        inside = format!("{{id: c{level}, type: flow, with: {{}}, body: {{nodes: [{inside}]}}}}");
    }
    format!("nodes: [{inside}]")
}

#[test]
fn calls_may_nest_four_deep_and_no_deeper() {
    assert!(validate(&flow(&tower(MAX_CALL_DEPTH))).is_ok());
    let e = errors(&tower(MAX_CALL_DEPTH + 1));
    assert!(matches!(&e[..], [ValidationError::CallTooDeep(_)]), "{e:?}");
}

#[test]
fn a_group_of_steps_still_sees_what_the_flow_has() {
    // Without `with`, nothing changes: the steps inside read the flow's inputs.
    let graph = "nodes:\n  - id: g\n    type: flow\n    body:\n      nodes: [{id: r, type: agent, prompt: '{{inputs.topic}}'}]";
    assert!(validate(&flow(graph)).is_ok());
}

#[test]
fn a_step_manages_only_the_flows_its_file_keeps() {
    let found = errors("nodes: [{id: m, type: agent, prompt: go, manage: true}]");
    assert_eq!(found, [ValidationError::NothingToManage("m".into())]);

    const KEPT: &str = "flows:\n  build:\n    nodes: [{id: a, type: agent, prompt: build}]\n";
    validate(&flow(&format!(
        "{KEPT}nodes: [{{id: m, type: agent, prompt: go, manage: true}}]"
    )))
    .unwrap();
    // Planning changes nothing, and starting flows does.
    let found = errors(&format!(
        "{KEPT}nodes: [{{id: m, type: agent, prompt: go, manage: true, mode: plan}}]"
    ));
    assert_eq!(found, [ValidationError::ManageWhilePlanning("m".into())]);
}

#[test]
fn a_step_says_how_its_work_is_checked_and_what_happens_when_it_fails() {
    let kept = "flows:\n  again:\n    inputs: { task: { type: text }, error: { type: text } }\n    nodes: [{id: a, type: agent, prompt: \"Do {{inputs.task}}: {{inputs.error}}\"}]\n";
    let made = flow(&format!(
        "{kept}nodes: [{{id: m, type: agent, prompt: go, check: npm test passes, on_fail: {{retry: 2, model: strong, flow: again}}}}]"
    ));
    validate(&made).unwrap();

    // Written and read again, nothing is lost.
    let text = to_markdown(&made).unwrap();
    assert!(text.contains("check: npm test passes"), "{text}");
    assert_eq!(parse(&text).unwrap().graph, made.graph);

    // A step that says neither is written as before.
    let plain = to_markdown(&flow("nodes: [{id: m, type: agent, prompt: go}]")).unwrap();
    assert!(
        !plain.contains("on_fail") && !plain.contains("check"),
        "{plain}"
    );
}

#[test]
fn a_backup_flow_is_one_the_file_keeps_and_retries_are_few() {
    let found = errors("nodes: [{id: m, type: agent, prompt: go, on_fail: {flow: nowhere}}]");
    assert_eq!(
        found,
        [ValidationError::NoBackup {
            node: "m".into(),
            flow: "nowhere".into()
        }]
    );

    let found = errors("nodes: [{id: m, type: agent, prompt: go, on_fail: {retry: 4}}]");
    assert_eq!(found, [ValidationError::TooManyRetries("m".into())]);

    let found = errors("nodes: [{id: m, type: agent, prompt: go, check: \" \"}]");
    assert_eq!(found, [ValidationError::EmptyCheck("m".into())]);

    // Planning asks a person, who is the check.
    let found = errors("nodes: [{id: m, type: agent, prompt: go, check: it works, mode: plan}]");
    assert_eq!(found, [ValidationError::CheckWhilePlanning("m".into())]);
}

fn does(permissions: &str, steps: &str) -> Vec<ValidationError> {
    let file = format!(
        "---\nflowagent: 1\nname: t\npermissions: [{permissions}]\ninputs:\n  shop: {{type: text}}\n---\n\n```flow\nnodes:\n  - id: look\n    type: do\n    steps: [{steps}]\nedges: []\n```\n"
    );
    validate(&parse(&file).unwrap()).err().unwrap_or_default()
}

#[test]
fn a_step_that_noon_does_says_what_it_works_in() {
    let fine = [
        (
            "Browse",
            "'open https://a.example/{{inputs.shop}}', collect",
        ),
        ("Browse", "'search \"kites {{inputs.shop}}\"'"),
        ("Browse", "'read https://a.example/'"),
        (
            "'Browse(a.example)'",
            "'open {{inputs.shop}}', 'press \"Next\"'",
        ),
        ("'Desktop(steam)'", "'open \"Steam\"', 'press \"Library\"'"),
        (
            "'Desktop(chrome)'",
            "'open https://a.example/ in \"chrome\"', read",
        ),
    ];
    for (permissions, steps) in fine {
        assert_eq!(does(permissions, steps), [], "{steps}");
    }
    // Room between the lines is for the reader.
    let spaced = "'open https://a.example/', '', ' ', collect";
    assert_eq!(does("Browse", spaced), []);
    let wrong = [
        ("Browse", "", "no steps"),
        ("Browse", "'press \"Next\"'", "begins with"),
        (
            "Browse",
            "'open https://a.example/', 'do \"buy it\"'",
            "agent",
        ),
        ("Browse", "'open https://a.example/', 'dance'", "`dance`"),
        (
            "Browse",
            "'open https://a.example/', '{{inputs.shop}}'",
            "begins with",
        ),
        ("Read", "'open https://a.example/'", "Browse"),
        ("'Desktop(steam)'", "'search kites'", "Browse"),
        ("Read", "'open \"Steam\"'", "Desktop"),
        (
            "Browse",
            "'open https://a.example/{{inputs.shops}}'",
            "shops",
        ),
    ];
    for (permissions, steps, why) in wrong {
        let found = does(permissions, steps);
        let said: Vec<String> = found.iter().map(ToString::to_string).collect();
        assert!(
            said.iter().any(|one| one.contains(why)),
            "{steps}: {said:?}"
        );
    }
    let many = vec!["collect"; 60].join(", ");
    assert_ne!(
        does("Browse", &format!("'open https://a.example/', {many}")),
        []
    );
}

#[test]
fn a_step_that_noon_does_says_what_comes_after_a_failure() {
    let file = "---\nflowagent: 1\nname: t\npermissions: [Browse]\n---\n\n```flow\nnodes:\n  - id: look\n    type: do\n    steps: ['read https://a.example/']\n    on_fail: {retry: 1, model: cheap, leave_out: true}\nedges: []\n```\n";
    let flow = parse(file).unwrap();
    assert_eq!(validate(&flow), Ok(()));
    let again = to_markdown(&flow).unwrap();
    assert!(
        again.contains("type: do") && again.contains("model: cheap"),
        "{again}"
    );
    assert_eq!(parse(&again).unwrap().graph, flow.graph);
}
