//! The models Gemini CLI and Codex can be given. Neither program prints a list, so
//! these are kept here, from the makers' own pages as read in December 2026:
//! Google's price list for the Gemini API, limited to what Gemini CLI 0.74 knows,
//! and OpenAI's pages on Codex models and plans. A model not listed here can still
//! be typed in. OpenCode prints its own list, so it needs none.

use flow_agent::probe::ModelInfo;
use flow_runner::Provider;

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
