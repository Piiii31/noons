//! What there is on this computer already for what the person asks, found by its words before a
//! model reads the message: so that it is used, and not made, looked for or installed again.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use flow_agent::skills::text_in;
use flow_core::ToolRef;
use flow_runner::{find_skill, skill_search_dirs};

use crate::chooser::stays_here;
use crate::connectors::{about_connector, read_claude_servers, ready_connectors};
use crate::create::edit_distance;
use crate::discover::{line, local_programs};
use crate::earlier::words;
use crate::library::Library;
use crate::reach::jobs;
use crate::skills::available_skills;
use crate::tools::tools_dir;

/// What a thing is, which says how it is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Flow,
    Skill,
    /// A step of a flow can name it now.
    Connector,
    /// Claude Code has it; for flows it has to be set up first.
    ToSetUp,
    Program,
    /// Steps in apps or on pages that did what was asked, one on each line of `about`.
    Job,
}

/// Something the person has: a flow, a skill, a connector or a program.
#[derive(Debug, Clone, PartialEq)]
pub struct Thing {
    pub kind: Kind,
    pub name: String,
    pub about: String,
}

impl Thing {
    fn new(kind: Kind, name: &str, about: &str) -> Thing {
        let (name, about) = (name.into(), about.into());
        Thing { kind, name, about }
    }
}

/// A thing that has to do with a text.
pub(crate) struct Fit<'a> {
    pub thing: &'a Thing,
    /// The text calls it by its name, so that it is clearly meant.
    pub named: bool,
    /// It speaks of all that the text is about.
    pub whole: bool,
}

/// The most that are told of with one message.
const MOST: usize = 5;
/// How many names are told of when somebody asks for a skill that is not there.
const NEAREST: usize = 10;
/// How much of a skill goes along with a message.
const SKILL_LETTERS: usize = 6_000;

/// Words of a request, or of what a thing says of itself, that say nothing about its subject.
const ASKING: &str =
    "about add again also always any anything app ask best better big both bring build call \
    change check code com come could create data different each easy edit error every \
    example existing file find first fix folder friendly get give going good great hello \
    help here http improve include including input into job just keep kind know let like \
    line list local long look many mean mention more most much must need next nice now one \
    only open other output page person place please program project put question quick read \
    really right run same save say see set short shorter should show simple skill small \
    something start step still such sure take task tell text than thank their them there \
    these they thing think time today tool trigger try turn update use user using want way \
    well where which why work would write www yes your";

/// Everything the person has that a chat in this folder can use, its own flows first. `claude` is
/// the file in which Claude Code keeps its connectors.
pub fn things(data: &Path, folder: &Path, claude: Option<&Path>) -> Vec<Thing> {
    let mut has: Vec<Thing> = Library::new(data)
        .here_first(folder)
        .iter()
        .map(|flow| Thing::new(Kind::Flow, &flow.name, &flow.description))
        .collect();
    has.extend(skills(folder));
    let ready = ready_connectors(data, folder);
    let connector = |kind, name: &str, config| Thing::new(kind, name, &about_connector(config));
    has.extend(
        ready
            .iter()
            .map(|(name, config)| connector(Kind::Connector, name, config)),
    );
    let known = claude.map(|file| read_claude_servers(file, folder));
    let others = known
        .iter()
        .flatten()
        .filter(|one| !ready.contains_key(&one.name));
    has.extend(others.map(|one| connector(Kind::ToSetUp, &one.name, &one.config)));
    has.extend(programs(&local_programs(&tools_dir(data))));
    has
}

/// The jobs in apps and on pages that worked before, for this model to go by.
pub fn done_jobs(data: &Path, model: &str) -> Vec<Thing> {
    // What was asked of a model on this computer is told to no other.
    let here = stays_here(model);
    let all = jobs(data).unwrap_or_default().into_iter();
    all.filter(|job| here || !job.here)
        .map(|job| Thing::new(Kind::Job, &job.asked, &job.told().join("\n")))
        .collect()
}

/// The skills a chat in this folder can use.
pub(crate) fn skills(folder: &Path) -> Vec<Thing> {
    let all = available_skills(folder).into_iter();
    all.map(|(name, about)| Thing::new(Kind::Skill, &name, &about))
        .collect()
}

pub(crate) fn programs(installed: &[ToolRef]) -> Vec<Thing> {
    let all = installed.iter();
    all.map(|one| Thing::new(Kind::Program, &one.name, &one.about))
        .collect()
}

/// An installed skill, to work by, or which there are with a name like that.
pub(crate) fn skill_text(folder: &Path, name: &str) -> Result<String, String> {
    if let Ok(place) = find_skill(name, &skill_search_dirs(folder)) {
        if let Some(text) = text_in(&place) {
            return Ok(format!(
                "The skill `{name}`; its files are in {}.\n\n{text}",
                place.display()
            ));
        }
    }
    let mut names: Vec<String> = skills(folder).into_iter().map(|one| one.name).collect();
    names.sort_by_key(|other| edit_distance(name, other));
    names.truncate(NEAREST);
    Err(match names.is_empty() {
        true => format!("there is no skill called {name}, and none is installed"),
        false => format!(
            "there is no skill called {name}. Those with the nearest names: {}",
            names.join(", ")
        ),
    })
}

/// What is here already for what somebody asks, for the model that reads it. Leaves out what is
/// in `told`, and adds to it what it tells.
pub(crate) fn here_already(
    things: &[Thing],
    folder: &Path,
    text: &str,
    told: &mut BTreeSet<String>,
) -> Option<String> {
    let mut found = fitting(things, text);
    found.retain(|fit| told.insert(fit.thing.name.clone()));
    if found.is_empty() {
        return None;
    }
    let mut said = String::from(
        "Already on this computer, found by the words of the message below. Use what fits before \
         you search, install or make anything; leave out what does not fit:",
    );
    for Fit { thing, .. } in &found {
        let Thing { kind, name, about } = thing;
        let about = line(about);
        said.push_str(&match kind {
            Kind::Flow => format!("\n- flow `{name}`: {about} (`run_flow` runs it)"),
            Kind::Skill => format!(
                "\n- skill `{name}`: {about} (`noon_use` with `read_skill` gives it; read it before \
                 you do such work)"
            ),
            Kind::Connector => format!(
                "\n- connector `{name}`: {about} (a step of a flow uses it with `mcp: [{name}]`)"
            ),
            Kind::ToSetUp => format!(
                "\n- connector `{name}`: {about} (not set up for flows yet; `noon_more` with `add` \
                 says how)"
            ),
            Kind::Program => format!(
                "\n- program `{name}`: {about} (a step of a flow uses it; `noon_use` with \
                 `find_programs` says how)"
            ),
            Kind::Job => format!(
                "\n- these steps of `do_steps` did it when the person asked \"{}\"; change what is \
                 different now:\n    {}",
                line(name),
                thing.about.replace('\n', "\n    ")
            ),
        });
    }
    let mut clear = found
        .iter()
        .filter(|fit| fit.named && fit.thing.kind == Kind::Skill);
    let only = clear.next().filter(|_| clear.next().is_none());
    if let Some(Ok(text)) = only.map(|fit| skill_text(folder, &fit.thing.name)) {
        let start: String = text.chars().take(SKILL_LETTERS).collect();
        let more = match start.len() < text.len() {
            true => "\n[cut: `read_skill` gives all of it]",
            false => "",
        };
        said.push_str(&format!(
            "\n\nWork by this one where it fits. {start}{more}"
        ));
    }
    Some(said)
}

/// Those of `things` that have to do with a text, the best first.
pub(crate) fn fitting<'a>(things: &'a [Thing], text: &str) -> Vec<Fit<'a>> {
    let about: Vec<_> = things
        .iter()
        .map(|thing| {
            let all = format!("{} {}", thing.name, thing.about);
            (subject(&thing.name), subject(&all))
        })
        .collect();
    let mut often: BTreeMap<&str, usize> = BTreeMap::new();
    for word in about.iter().flat_map(|(_, all)| all) {
        *often.entry(word).or_default() += 1;
    }
    let asked = subject(&both_ends(text));
    let known: BTreeSet<&str> = asked.iter().filter_map(|w| meant(w, &often)).collect();
    // The more somebody writes, the more words are shared by chance.
    let enough = 2 + usize::from(asked.len() > 12) + usize::from(asked.len() > 30);
    let mut found: Vec<(f64, Fit)> = things
        .iter()
        .zip(&about)
        .filter_map(|(thing, (name, all))| {
            let shared: Vec<&str> = known.iter().copied().filter(|w| all.contains(*w)).collect();
            let rare = |word: &str, most: usize| often[word] <= most;
            let mut named = shared.iter().filter(|word| name.contains(**word));
            // Its name says what it is for, in a short message with one of its words.
            let by_name = |word: &&str| rare(word, (things.len() / 10).max(3));
            let whole = named.clone().count() == name.len() && named.clone().any(&by_name);
            let called = whole || (asked.len() <= 8 && named.any(by_name));
            // One word is enough when it is half of what is asked, and next to nothing else says it.
            let half = shared.len() * 2 >= asked.len()
                && shared.iter().any(|w| rare(w, (things.len() / 50).max(1)));
            if !called && !half && shared.len() < enough {
                return None;
            }
            let weight = |word: &&str| {
                let weight = (1.0 + things.len() as f64 / often[*word] as f64).ln();
                weight * if name.contains(*word) { 3.0 } else { 1.0 }
            };
            let score = shared.iter().map(weight).sum();
            let all = shared.len() == asked.len();
            let named = whole && (shared.len() > 1 || all);
            let whole = all;
            Some((
                score,
                Fit {
                    thing,
                    named,
                    whole,
                },
            ))
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let best = found.first().map_or(0.0, |(score, ..)| *score);
    found.retain(|(score, ..)| score * 2.0 >= best);
    found.truncate(MOST);
    found.into_iter().map(|(_, fit)| fit).collect()
}

/// The words of a text that say what it is about.
pub(crate) fn subject(text: &str) -> BTreeSet<String> {
    let mut words = words(text);
    words.retain(|word| !ASKING.split(' ').any(|skipped| skipped == word));
    words
}

/// The word as the things write it: the same one, or the one it is when it was typed wrong.
fn meant<'a>(word: &str, often: &BTreeMap<&'a str, usize>) -> Option<&'a str> {
    if let Some((same, _)) = often.get_key_value(word) {
        return Some(same);
    }
    let allowed = match word.chars().count() {
        0..=4 => return None,
        5..=8 => 1,
        _ => 2,
    };
    let near = often
        .keys()
        .map(|other| (edit_distance(word, other), *other));
    let best = near.filter(|(apart, _)| *apart <= allowed).min();
    best.map(|(_, other)| other)
}

/// Where a long message says what is wanted: at its start or at its end.
fn both_ends(text: &str) -> String {
    let letters: Vec<char> = text.chars().collect();
    match letters.len() {
        0..=2000 => text.into(),
        long => letters[..1500]
            .iter()
            .chain(&[' '])
            .chain(&letters[long - 500..])
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// What somebody has: skills with what their makers say of them, and things of their own.
    fn has() -> Vec<Thing> {
        let things = [
            (Kind::Skill, "pdf", "Use this skill whenever the user wants to do anything with PDF files. This includes reading or extracting text/tables from PDFs, combining or merging multiple PDFs into one, splitting PDFs apart, rotating pages, adding watermarks, creating new PDFs, filling PDF forms, encrypting/decrypting PDFs, extracting images, and OCR on scanned PDFs to make them searchable. If the user mentions a .pdf file or asks to produce one, use this skill."),
            (Kind::Skill, "docx", "Use this skill whenever the user wants to create, read, edit, or manipulate Word documents (.docx files). Triggers include: any mention of 'Word doc', 'word document', '.docx', or requests to produce professional documents with formatting like tables of contents, headings, page numbers, or letterheads. Also use when extracting or reorganizing content from .docx files, inserting or replacing images in documents, performing find-and-replace in Word files, working with tracked changes or comments, or converting content into a polished Word document. If the user asks for a 'report', 'memo', 'letter', 'template', or similar deliverable as a Word or .docx file, use this skill."),
            (Kind::Skill, "pptx", "Use this skill any time a .pptx file is involved in any way, as input, output, or both. This includes: creating slide decks, pitch decks, or presentations; reading, parsing, or extracting text from any .pptx file; editing, modifying, or updating existing presentations; combining or splitting slide files; working with templates, layouts, speaker notes, or comments."),
            (Kind::Skill, "xlsx", "Use this skill any time a spreadsheet file is the primary input or output. This means any task where the user wants to: open, read, edit, or fix an existing .xlsx, .xlsm, .csv, or .tsv file (e.g., adding columns, computing formulas, formatting, charting, cleaning messy data); create a new spreadsheet from scratch or from other data sources; or convert between tabular file formats."),
            (Kind::Skill, "frontend-design", "Create distinctive, production-grade frontend interfaces with high design quality. Use this skill when the user asks to build web components, pages, artifacts, posters, or applications (examples include websites, landing pages, dashboards, React components, HTML/CSS layouts, or when styling/beautifying any web UI). Generates creative, polished code and UI design that avoids generic AI aesthetics."),
            (Kind::Skill, "skill-creator", "Create new skills, modify and improve existing skills, and measure skill performance. Use when users want to create a skill from scratch, edit, or optimize an existing skill, run evals to test a skill, or benchmark skill performance with variance analysis."),
            (Kind::Skill, "webapp-testing", "Toolkit for interacting with and testing local web applications using Playwright. Supports verifying frontend functionality, debugging UI behavior, capturing browser screenshots, and viewing browser logs."),
            (Kind::Flow, "Weekly report", "Reads the notes of the week and writes a report."),
            (Kind::Flow, "Bakery site", "Makes a one-page site for a bakery."),
            (Kind::Flow, "Invoice reader", "Reads an invoice as PDF and writes a row into a table."),
            (Kind::Flow, "Morning news", "The news of the day in ten lines."),
            (Kind::Connector, "gmail", "gmailmcp.googleapis.com"),
            (Kind::ToSetUp, "notion", "mcp.notion.com"),
            (Kind::Program, "yt-dlp", "Downloads videos and music from YouTube and other sites"),
            (Kind::Program, "whisper", "Turns speech in audio files into text"),
        ];
        things
            .map(|(kind, name, about)| Thing::new(kind, name, about))
            .into()
    }

    #[test]
    fn what_there_is_already_is_found_by_the_words_of_a_message() {
        let things = has();
        for (asked, best) in [
            ("I need a skill for PDF files", "pdf"),
            ("fill in the form in D:\\forms\\visa.pdf for me", "pdf"),
            (
                "run my weekly report, the notes are in D:\\notes",
                "Weekly report",
            ),
            (
                "my bakery flow should also make a contact page",
                "Bakery site",
            ),
            (
                "I want a website for my bakery with 5 pages: home, menu, about, gallery, contact.",
                "Bakery site",
            ),
            ("make a presentation about coffee", "pptx"),
            (
                "whenever a new pdf lands in D:\\inbox, read the invoice and add it to the table",
                "Invoice reader",
            ),
            (
                "connect my gmail so that a flow can send the report",
                "gmail",
            ),
            ("put this into notion", "notion"),
            ("download the music of this youtube video", "yt-dlp"),
            ("write a word document with the minutes", "docx"),
            // Named in passing, in a message with much else in it.
            ("look at the sales of last month in D:\\sales, compare them with the plan of the owner, then run my weekly report with that and send it to Dana before friday noon", "Weekly report"),
            // Typed fast.
            ("runn my wekly reprot", "Weekly report"),
            ("read the invocie and tell me the sum", "Invoice reader"),
            ("make a presentaton about coffee", "pptx"),
        ] {
            let found = fitting(&things, asked);
            let names: Vec<_> = found.iter().map(|fit| &fit.thing.name).collect();
            assert_eq!(
                names.first().copied(),
                Some(&best.to_string()),
                "{asked}: {names:?}"
            );
            assert!(found.len() <= MOST, "{asked}: {names:?}");
        }
    }

    #[test]
    fn everything_the_person_has_is_listed_with_what_it_is() {
        let (data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (data, folder) = (data.path(), folder.path());
        let write = |path: std::path::PathBuf, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        };
        let flow = "---\nflowagent: 1\nname: Bakery page\ndescription: Writes the page\n---\n\
                    ```flow\nnodes:\n  - { id: a, type: agent, prompt: go }\nedges: []\n```\n";
        let flow = write(folder.join("flows/bakery.md"), flow);
        Library::new(data).record(&flow).unwrap();
        let skill = folder.join(".claude/skills/zz-style/SKILL.md");
        write(skill, "---\ndescription: How we write\n---\nx\n");
        let mail = serde_json::json!({ "url": "https://mail.example/mcp?key=secret" });
        let added = crate::connectors::Added::new(data);
        added.add("mail", &mail).unwrap();
        // Claude Code knows that one too, and one more.
        let notes = serde_json::json!({ "command": "npx", "args": ["notes-mcp"] });
        let claude = serde_json::json!({ "mcpServers": { "mail": mail, "notes": notes } });
        let claude = write(data.join("claude.json"), &claude.to_string());
        let program = ToolRef {
            name: "shop-finder".into(),
            about: "Finds shops".into(),
            repo: "o/shops".into(),
            git_ref: "3".repeat(40),
            run: "python main.py".into(),
            release: None,
            setup: Vec::new(),
            env: Vec::new(),
        };
        let mark = tools_dir(data).join(program.folder_name());
        let mark = mark.join(flow_core::TOOL_READY);
        write(mark, &serde_json::to_string(&program).unwrap());

        let has = things(data, folder, Some(&claude));

        // The skills of the whole computer are there too, whichever those are.
        let mine = |thing: &&Thing| thing.kind != Kind::Skill || thing.name == "zz-style";
        let has: Vec<Thing> = has.iter().filter(mine).cloned().collect();
        assert_eq!(
            has,
            [
                Thing::new(Kind::Flow, "Bakery page", "Writes the page"),
                Thing::new(Kind::Skill, "zz-style", "How we write"),
                Thing::new(Kind::Connector, "mail", "mail.example"),
                Thing::new(Kind::ToSetUp, "notes", "npx notes-mcp"),
                Thing::new(Kind::Program, "shop-finder", "Finds shops"),
            ]
        );
    }

    #[test]
    fn a_message_about_something_else_finds_nothing() {
        let things = has();
        for asked in [
            "hello",
            "what is 15 percent of 240",
            "yes, go on",
            "what is the capital of Tunisia?",
            "open steam and look for portal in my library",
            "what are the best restaurants in Hammamet",
            "cheapest rental car in Tunisia in January?",
            "how do I turn on dark mode in discord? show me",
            "write a poem about my cat",
            "why is the sky blue",
            "make it shorter and more friendly",
            "translate this text to French",
            "fix the error in my code",
            "",
        ] {
            let names: Vec<_> = fitting(&things, asked)
                .into_iter()
                .map(|fit| fit.thing.name.clone())
                .collect();
            assert!(names.is_empty(), "{asked}: {names:?}");
        }
    }

    #[test]
    fn only_what_is_clearly_meant_is_called_so() {
        let things = has();
        let clear = |asked: &str| -> Vec<String> {
            let found = fitting(&things, asked).into_iter();
            found
                .filter(|fit| fit.named)
                .map(|fit| fit.thing.name.clone())
                .collect()
        };
        for (asked, wanted) in [
            ("I need a skill for PDF files", vec!["pdf"]),
            (
                "fill in the form in D:\\forms\\visa.pdf for me",
                vec!["pdf"],
            ),
            ("run my weekly report", vec!["Weekly report"]),
            // All of its name counts, and one word of it only shows it.
            ("write a report about the bakery", vec![]),
            // It says something of a presentation, and is not called so.
            ("make a presentation about coffee", vec![]),
            ("what is the capital of Tunisia?", vec![]),
        ] {
            assert_eq!(clear(asked), wanted, "{asked}");
        }
    }

    #[test]
    fn a_job_that_was_done_before_goes_along_with_its_steps() {
        let data = tempfile::tempdir().unwrap();
        let job = |asked: &str, typed: &str, here: bool| {
            let steps = [
                "open \"Steam\"".into(),
                "press \"Library\"".into(),
                format!("type \"{typed}\" in \"Search\""),
            ];
            let lines = steps.map(|step| json!({ "step": step, "asks": false }));
            json!({ "asked": asked, "lines": lines, "clean": 1, "here": here })
        };
        let all = json!([
            job(
                "Open Steam and look for Portal in the library",
                "portal",
                false
            ),
            job(
                "put my street into the steam profile",
                "12 Hill Road",
                false
            ),
            job("steam with a local model", "x", true),
        ]);
        std::fs::write(data.path().join("done-before.json"), all.to_string()).unwrap();

        let known = done_jobs(data.path(), "haiku");
        assert_eq!(
            (known.len(), done_jobs(data.path(), "ollama:llama3").len()),
            (2, 3)
        );
        let folder = data.path();
        let mut told = BTreeSet::new();
        let asked = "can you search my steam library for doom";
        let said = here_already(&known, folder, asked, &mut told).unwrap();
        let steps = "    open \"Steam\"\n    press \"Library\"\n    type \"portal\" in \"Search\"";
        assert!(
            said.contains(steps) && said.contains("`do_steps`"),
            "{said}"
        );
        // What was typed there and not asked for in these words stays here.
        assert!(!said.contains("Hill"), "{said}");
        let said = here_already(
            &known,
            folder,
            "my street in the steam profile",
            &mut BTreeSet::new(),
        );
        let said = said.unwrap();
        assert!(said.contains("type \"…\" in \"Search\""), "{said}");
    }
}
