//! The models Gemini CLI and Codex can be given. The programs and Google are asked for
//! them; what is kept here adds what they do not say, such as what is free, and stands in
//! when they cannot be asked. It is from the makers' own pages as read in December 2026:
//! Google's price list for the Gemini API, limited to what Gemini CLI 0.74 knows, and
//! OpenAI's pages on Codex models and plans. A model not listed here can still be typed in.

use flow_agent::probe::ModelInfo;
use flow_runner::Provider;
use serde_json::Value;

/// Gemini's free models cost nothing on the free tier of an API key.
const FREE_WITH_KEY: &str = "Free with an API key";

/// What Google's pages say Gemini's own models read, and its open Gemma models.
const GEMINI_READS: &[&str] = &["text", "image", "pdf", "audio", "video"];
const GEMMA_READS: &[&str] = &["text", "image"];

/// What OpenAI's pages say each Codex model reads: all see pictures, Astra hears too.
const CODEX_READS: &[&str] = &["text", "image"];
const ASTRA_READS: &[&str] = &["text", "image", "audio"];

fn kinds(of: &[&str]) -> Vec<String> {
    of.iter().map(|kind| kind.to_string()).collect()
}

/// Dollars for a million tokens read, then written. `None` where the free tier
/// covers the model.
type Price = Option<(f64, f64)>;

/// Gemini CLI's models, the newest first: id, name and price.
const GEMINI: [(&str, &str, Price); 8] = [
    ("gemini-3.8-flash", "Gemini 3.8 Flash", None),
    ("gemini-3.5-flash-lite", "Gemini 3.5 Flash-Lite", None),
    ("gemini-3.1-flash-lite", "Gemini 3.1 Flash-Lite", None),
    ("gemini-3-flash-preview", "Gemini 3 Flash (preview)", None),
    ("gemini-2.5-flash-lite", "Gemini 2.5 Flash-Lite", None),
    ("gemma-4-31b-it", "Gemma 4 31B", None),
    ("gemma-4-26b-a4b-it", "Gemma 4 26B", None),
    (
        "gemini-3.1-pro-preview",
        "Gemini 3.1 Pro (preview)",
        Some((2.0, 12.0)),
    ),
];

/// Codex's models. The free ChatGPT plan has Luna; the others need a paid plan or
/// an API key.
const CODEX: [(&str, &str, bool); 4] = [
    ("gpt-6-luna", "GPT-6 Luna", true),
    ("gpt-6.3-astra", "GPT-6.3 Astra", false),
    ("gpt-6.2-sol", "GPT-6.2 Sol", false),
    ("gpt-6.1-terra", "GPT-6.1 Terra", false),
];

fn one(id: &str, name: &str, free: bool) -> ModelInfo {
    ModelInfo {
        id: id.into(),
        name: name.into(),
        free,
        // Each is a coding program's model, and works with tools.
        tools: Some(true),
        context: None,
        input_price: None,
        output_price: None,
        note: None,
        takes: Vec::new(),
        gives: kinds(&["text"]),
    }
}

/// Google's list holds voices and picture makers too, which a step cannot be given to.
fn talks(id: &str) -> bool {
    const NOT: [&str; 7] = [
        "-tts",
        "image",
        "embedding",
        "audio",
        "-live",
        "robotics",
        "computer-use",
    ];
    !NOT.iter().any(|word| id.contains(word))
}

/// What `gemini models list` prints as JSON. It may say something else before.
pub(crate) fn geminis(said: &str) -> Vec<ModelInfo> {
    let list: Vec<Value> = said
        .match_indices('[')
        .find_map(|(at, _)| serde_json::from_str(&said[at..]).ok())
        .unwrap_or_default();
    list.iter()
        .filter_map(|model| {
            let id = model["modelId"].as_str()?;
            Some(ModelInfo {
                context: model["contextLimits"]["inputTokens"].as_u64(),
                note: Some("Your Google sign-in or key".into()),
                ..one(id, model["name"].as_str().unwrap_or(id), false)
            })
        })
        .collect()
}

/// A program's own list, with what is kept here of each model it names.
pub(crate) fn merged(provider: Provider, live: Vec<ModelInfo>) -> Vec<ModelInfo> {
    let known = kept(provider).unwrap_or_default();
    live.into_iter()
        .filter(|model| provider != Provider::Gemini || talks(&model.id))
        .map(|mut model| {
            model.tools = Some(true);
            match known.iter().find(|one| one.id == model.id) {
                Some(own) => {
                    if model.name == model.id {
                        model.name = own.name.clone();
                    }
                    model.free = own.free;
                    model.note = own.note.clone();
                    model.input_price = own.input_price;
                    model.output_price = own.output_price;
                    if model.takes.is_empty() {
                        model.takes = own.takes.clone();
                    }
                }
                None => {
                    if provider == Provider::Codex {
                        model.note = Some("ChatGPT Plus or an API key".into());
                    }
                    if model.takes.is_empty() {
                        model.takes = kinds(match model.id.starts_with("gemma") {
                            true => GEMMA_READS,
                            false => GEMINI_READS,
                        });
                    }
                }
            }
            model
        })
        .collect()
}

/// Google's list is in no order of use: those known come first, then the newest names.
pub(crate) fn googles_in_order(mut list: Vec<ModelInfo>) -> Vec<ModelInfo> {
    let known = kept(Provider::Gemini).unwrap_or_default();
    let place = |id: &str| known.iter().position(|one| one.id == id);
    let at = |model: &ModelInfo| place(&model.id).unwrap_or(usize::MAX);
    list.sort_by(|one, other| at(one).cmp(&at(other)).then_with(|| other.id.cmp(&one.id)));
    list
}

/// The list kept here for a program, or `None` where it prints its own.
pub(crate) fn kept(provider: Provider) -> Option<Vec<ModelInfo>> {
    match provider {
        Provider::Gemini => Some(
            GEMINI
                .iter()
                .map(|&(id, name, price)| ModelInfo {
                    input_price: price.map(|(read, _)| read),
                    output_price: price.map(|(_, written)| written),
                    note: price.is_none().then(|| FREE_WITH_KEY.to_string()),
                    takes: kinds(match id.starts_with("gemma") {
                        true => GEMMA_READS,
                        false => GEMINI_READS,
                    }),
                    ..one(id, name, price.is_none())
                })
                .collect(),
        ),
        Provider::Codex => Some(
            CODEX
                .iter()
                .map(|&(id, name, free)| ModelInfo {
                    note: Some(
                        match free {
                            true => "Free ChatGPT plan, with limits",
                            false => "ChatGPT Plus or an API key",
                        }
                        .to_string(),
                    ),
                    takes: kinds(match id.ends_with("-astra") {
                        true => ASTRA_READS,
                        false => CODEX_READS,
                    }),
                    ..one(id, name, free)
                })
                .collect(),
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live(id: &str) -> ModelInfo {
        ModelInfo {
            context: Some(500_000),
            tools: None,
            takes: Vec::new(),
            ..one(id, &id.to_uppercase(), false)
        }
    }

    fn ids(list: &[ModelInfo]) -> Vec<&str> {
        list.iter().map(|one| one.id.as_str()).collect()
    }

    #[test]
    fn googles_list_keeps_what_is_known_of_each_and_leaves_out_what_cannot_talk() {
        let list = googles_in_order(merged(
            Provider::Gemini,
            [
                "gemini-9-pro",
                "gemini-3.5-flash-lite",
                "gemini-9-flash-tts",
                "gemini-3.8-flash",
                "gemini-10-flash-image",
            ]
            .map(live)
            .into(),
        ));
        // Those that are known come first, in the order kept.
        assert_eq!(
            ids(&list),
            ["gemini-3.8-flash", "gemini-3.5-flash-lite", "gemini-9-pro"]
        );
        assert!(list[0].free && list[0].note.as_deref() == Some(FREE_WITH_KEY));
        assert_eq!(list[0].context, Some(500_000), "what Google says stands");
        // Nothing is claimed of the price of one that is new.
        assert!(!list[2].free && list[2].note.is_none() && list[2].input_price.is_none());
        assert_eq!(list[2].tools, Some(true));
        assert!(list[2].takes.iter().any(|kind| kind == "image"));
    }

    #[test]
    fn geminis_own_list_is_read_in_its_order_with_what_is_known_of_each() {
        let said = "[INFO] Loaded cached credentials.\n[\n  { \"modelId\": \"gemini-9-pro\", \"name\": \"gemini-9-pro\", \"contextLimits\": { \"inputTokens\": 2000000 } },\n  { \"modelId\": \"gemini-3.8-flash\", \"name\": \"gemini-3.8-flash\" }\n]\n";
        let list = merged(Provider::Gemini, geminis(said));
        assert_eq!(ids(&list), ["gemini-9-pro", "gemini-3.8-flash"]);
        assert_eq!(list[0].context, Some(2_000_000));
        assert_eq!(list[0].note.as_deref(), Some("Your Google sign-in or key"));
        assert_eq!(list[1].name, "Gemini 3.8 Flash");
        assert!(list[1].free);
        assert!(geminis("Error: not signed in").is_empty());
    }

    #[test]
    fn codexs_list_stays_in_its_order_and_says_what_each_takes_to_use() {
        let list = merged(
            Provider::Codex,
            ["gpt-7-new", "gpt-6-luna"].map(live).into(),
        );
        assert_eq!(ids(&list), ["gpt-7-new", "gpt-6-luna"]);
        assert_eq!(list[0].note.as_deref(), Some("ChatGPT Plus or an API key"));
        assert!(list[1].free);
    }
}
