//! Shows a run in the terminal. One node writes live at a time; others that run
//! in parallel are held back and printed whole, so their text never mixes.

use std::collections::HashMap;
use std::io::Write;

use flow_runner::{HelperNews, RunEvent, Why};

/// Drops characters that could move the cursor, recolour or reorder text.
/// Everything printed from a flow file or a model goes through this.
pub fn clean(text: &str) -> String {
    text.chars()
        .filter(|&c| {
            let reorders = matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            c == '\n' || c == '\t' || !(c.is_control() || reorders)
        })
        .collect()
}

struct Block {
    node: String,
    text: String,
    end: Option<String>,
}

pub struct Printer<W> {
    out: W,
    live: Option<String>,
    waiting: Vec<Block>,
    /// The names of the helpers at work, by step and helper.
    helpers: HashMap<(String, String), String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

impl<W: Write> Printer<W> {
    pub fn new(out: W) -> Self {
        Printer {
            out,
            live: None,
            waiting: Vec::new(),
            helpers: HashMap::new(),
            input_tokens: 0,
            output_tokens: 0,
        }
    }

    #[cfg(test)]
    fn into_inner(self) -> W {
        self.out
    }

    pub fn event(&mut self, event: RunEvent) {
        match event {
            RunEvent::Started(node) => {
                self.waiting.push(Block {
                    node,
                    text: String::new(),
                    end: None,
                });
                self.promote();
            }
            RunEvent::Text { node, delta } => self.text(&node, &clean(&delta)),
            RunEvent::Warning { node, message } => {
                self.text(&node, &format!("\n! {}\n", clean(&message)))
            }
            RunEvent::Finished {
                node,
                cost_usd,
                input_tokens,
                output_tokens,
                ..
            } => {
                self.input_tokens += input_tokens;
                self.output_tokens += output_tokens;
                self.end(
                    node,
                    format!("done (${cost_usd:.4}, {input_tokens} tokens in, {output_tokens} out)"),
                );
            }
            RunEvent::Failed { node, error } => {
                self.end(node, format!("failed: {}", clean(&error)))
            }
            RunEvent::LeftOut { node, error } => self.end(
                node,
                format!("failed, and the flow went on without it: {}", clean(&error)),
            ),
            RunEvent::Paused {
                node,
                resets_at,
                reason,
                why,
                ..
            } => {
                let until = match resets_at {
                    Some(at) => format!(" (it lifts at unix time {at})"),
                    None => String::new(),
                };
                let what = match why {
                    Why::Limit => "at a limit",
                    Why::Gone => "the model cannot be had",
                    Why::Long => "too much for the model to read",
                };
                self.text(&node, &format!("\n! {what}: {}{until}\n", clean(&reason)));
            }
            RunEvent::Resumed { node } => self.text(&node, "\n(going on)\n"),
            // Passing words for a screen that can replace them, and what only
            // picking a run up again needs.
            RunEvent::Doing { .. }
            | RunEvent::Wrote { .. }
            | RunEvent::Given { .. }
            | RunEvent::Kept(_)
            | RunEvent::Session { .. }
            | RunEvent::Spent { .. }
            | RunEvent::Model { .. }
            | RunEvent::Fingerprint { .. } => {}
            RunEvent::Skipped(node) => self.end(node, "skipped: something before it failed".into()),
            // A loop never writes text of its own, so each round is a block that
            // is already complete.
            RunEvent::Progress { node, message } => {
                self.waiting.push(Block {
                    node,
                    text: String::new(),
                    end: Some(clean(&message)),
                });
                self.promote();
            }
            // What a helper found goes to its step, so only its coming and going.
            RunEvent::Helper { node, id, news } => match news {
                HelperNews::Started { name, .. } => {
                    let name = clean(&name);
                    self.text(&node, &format!("\n+ helper started: {name}\n"));
                    self.helpers.insert((node, id), name);
                }
                HelperNews::Doing { .. } => {}
                HelperNews::Ended { ok, .. } => {
                    if let Some(name) = self.helpers.remove(&(node.clone(), id)) {
                        let how = if ok { "finished" } else { "failed" };
                        self.text(&node, &format!("\n- helper {how}: {name}\n"));
                    }
                }
            },
        }
    }

    fn text(&mut self, node: &str, text: &str) {
        if self.live.as_deref() == Some(node) {
            let _ = write!(self.out, "{text}");
            let _ = self.out.flush();
        } else if let Some(block) = self.unfinished(node) {
            block.text.push_str(text);
        }
    }

    fn end(&mut self, node: String, line: String) {
        if self.live.as_ref() == Some(&node) {
            let _ = writeln!(self.out, "\n{line}");
            self.live = None;
        } else if let Some(block) = self.unfinished(&node) {
            block.end = Some(line);
        } else {
            // A node can fail or be skipped without ever starting.
            self.waiting.push(Block {
                node,
                text: String::new(),
                end: Some(line),
            });
        }
        self.promote();
    }

    /// A node inside a loop runs once per round, so only its open block counts.
    fn unfinished(&mut self, node: &str) -> Option<&mut Block> {
        self.waiting
            .iter_mut()
            .find(|b| b.node == node && b.end.is_none())
    }

    fn promote(&mut self) {
        while self.live.is_none() && !self.waiting.is_empty() {
            let block = self.waiting.remove(0);
            let _ = writeln!(self.out, "\n── {} ──", clean(&block.node));
            let _ = write!(self.out, "{}", block.text);
            match block.end {
                Some(line) => {
                    let _ = writeln!(self.out, "\n{line}");
                }
                None => self.live = Some(block.node),
            }
            let _ = self.out.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flow_runner::{HelperNews, RunEvent};

    fn text(node: &str, delta: &str) -> RunEvent {
        RunEvent::Text {
            node: node.into(),
            delta: delta.into(),
        }
    }

    fn done(node: &str) -> RunEvent {
        RunEvent::Finished {
            node: node.into(),
            cost_usd: 0.5,
            input_tokens: 1,
            output_tokens: 2,
            output: String::new(),
        }
    }

    #[test]
    fn a_loop_round_is_announced_without_swallowing_its_end() {
        let mut printer = Printer::new(Vec::new());
        for event in [
            RunEvent::Started("a".into()),
            RunEvent::Progress {
                node: "l".into(),
                message: "round 1 of up to 3".into(),
            },
            done("l"),
            done("a"),
        ] {
            printer.event(event);
        }
        let out = String::from_utf8(printer.into_inner()).unwrap();
        assert!(out.contains("round 1 of up to 3"), "{out}");
        assert_eq!(out.matches("done (").count(), 2, "{out}");
    }

    #[test]
    fn parallel_nodes_are_printed_one_after_the_other() {
        let mut printer = Printer::new(Vec::new());
        for event in [
            RunEvent::Started("a".into()),
            RunEvent::Started("b".into()),
            text("a", "a1 "),
            text("b", "b1 "),
            text("a", "a2"),
            RunEvent::Warning {
                node: "b".into(),
                message: "careful".into(),
            },
            text("b", "b2"),
            done("b"),
            done("a"),
            RunEvent::Skipped("c".into()),
            RunEvent::Failed {
                node: "d".into(),
                error: "no budget".into(),
            },
        ] {
            printer.event(event);
        }
        let out = String::from_utf8(printer.into_inner()).unwrap();
        let at = |s: &str| {
            out.find(s)
                .unwrap_or_else(|| panic!("{s} missing in {out}"))
        };
        assert!(out.contains("a1 a2"), "{out}");
        assert!(
            at("a1 a2") < at("── b ──") && at("── b ──") < at("b1 "),
            "{out}"
        );
        assert!(
            at("careful") < at("b2") && at("b2") < at("── c ──"),
            "{out}"
        );
        assert!(at("skipped") < at("no budget"), "{out}");
    }

    #[test]
    fn helpers_are_named_as_they_start_and_end() {
        let helper = |news| RunEvent::Helper {
            node: "a".into(),
            id: "h1".into(),
            news,
        };
        let ended = || HelperNews::Ended {
            ok: true,
            answer: "what it found".into(),
        };
        let mut printer = Printer::new(Vec::new());
        for event in [
            RunEvent::Started("a".into()),
            helper(HelperNews::Started {
                name: "Look\u{1b}[2J".into(),
                task: "look".into(),
            }),
            helper(HelperNews::Doing {
                doing: "Reading".into(),
            }),
            helper(ended()),
            // The same end is reported again, with more of the answer.
            helper(ended()),
            done("a"),
        ] {
            printer.event(event);
        }
        let out = String::from_utf8(printer.into_inner()).unwrap();
        assert!(out.contains("+ helper started: Look[2J"), "{out}");
        assert_eq!(
            out.matches("- helper finished: Look[2J").count(),
            1,
            "{out}"
        );
        assert!(!out.contains("what it found"), "{out}");
    }

    #[test]
    fn model_output_cannot_control_the_terminal() {
        let mut printer = Printer::new(Vec::new());
        printer.event(RunEvent::Started("a".into()));
        printer.event(text("a", "x\u{1b}[2Jy\n\tz"));
        let out = String::from_utf8(printer.into_inner()).unwrap();
        assert!(out.contains("x[2Jy\n\tz"), "{out:?}");
    }
}
