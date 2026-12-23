//! What a step costs. The prices are written down here, per million tokens, and
//! are estimates: a provider can change its own at any time. A model on this
//! computer costs nothing. For a service the person added, the prices are the
//! ones its own list gives. A paid model whose price is not known is counted at a
//! high price, so a spending limit still holds.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use flow_runner::Provider;
use serde::{Deserialize, Serialize};

use crate::probe::ModelInfo;

/// Dollars per million tokens.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub input: f64,
    pub output: f64,
}

/// For a paid model that is not listed.
const UNKNOWN: Price = Price {
    input: 5.0,
    output: 15.0,
};

const fn p(input: f64, output: f64) -> Price {
    Price { input, output }
}

/// The longest matching start wins, so `gpt-5-mini` is not priced as `gpt-5`.
const TABLE: &[(Provider, &str, Price)] = &[
    (Provider::OpenAi, "gpt-5-nano", p(0.05, 0.4)),
    (Provider::OpenAi, "gpt-5-mini", p(0.25, 2.0)),
    (Provider::OpenAi, "gpt-5", p(1.25, 10.0)),
    (Provider::OpenAi, "gpt-4.1-nano", p(0.1, 0.4)),
    (Provider::OpenAi, "gpt-4.1-mini", p(0.4, 1.6)),
    (Provider::OpenAi, "gpt-4.1", p(2.0, 8.0)),
    (Provider::OpenAi, "gpt-4o-mini", p(0.15, 0.6)),
    (Provider::OpenAi, "gpt-4o", p(2.5, 10.0)),
    (Provider::OpenAi, "o4-mini", p(1.1, 4.4)),
    (Provider::OpenAi, "o3", p(2.0, 8.0)),
    (Provider::Anthropic, "claude-fable-5-2", p(8.0, 40.0)),
    (Provider::Anthropic, "claude-fable-5", p(10.0, 50.0)),
    (Provider::Anthropic, "claude-opus-5-5", p(4.0, 20.0)),
    (Provider::Anthropic, "claude-opus-5-6", p(4.0, 20.0)),
    (Provider::Anthropic, "claude-opus", p(5.0, 25.0)),
    (Provider::Anthropic, "claude-sonnet-5", p(2.0, 10.0)),
    (Provider::Anthropic, "claude-sonnet", p(3.0, 15.0)),
    (Provider::Anthropic, "claude-haiku-5-5", p(0.1, 0.5)),
    (Provider::Anthropic, "claude-haiku", p(1.0, 5.0)),
    (Provider::DeepSeek, "deepseek-reasoner", p(0.55, 2.19)),
    (Provider::DeepSeek, "deepseek-chat", p(0.27, 1.1)),
    (Provider::Groq, "llama-3.1-8b", p(0.05, 0.08)),
    (Provider::Groq, "llama-3.3-70b", p(0.59, 0.79)),
    (Provider::Mistral, "mistral-small", p(0.2, 0.6)),
    (Provider::Mistral, "mistral-medium", p(0.4, 2.0)),
    (Provider::Mistral, "mistral-large", p(2.0, 6.0)),
    (Provider::Mistral, "codestral", p(0.3, 0.9)),
];

/// What the lists of added services said their models cost. Shared by every copy,
/// so that what one engine learns the next one knows.
#[derive(Debug, Clone, Default)]
pub struct Listed(Arc<Mutex<HashMap<(Provider, String), Price>>>);

impl Listed {
    /// Keeps the prices in a service's list. Noon's own providers are priced by its
    /// table, and are not taken from their lists.
    pub fn note(&self, provider: Provider, list: &[ModelInfo]) {
        if !matches!(provider, Provider::Custom(_)) {
            return;
        }
        let mut held = self.0.lock().unwrap_or_else(|held| held.into_inner());
        for model in list {
            let price = match (model.input_price, model.output_price) {
                (None, None) => UNKNOWN,
                (input, output) => Price {
                    input: input.unwrap_or(UNKNOWN.input),
                    output: output.unwrap_or(UNKNOWN.output),
                },
            };
            held.insert((provider, model.id.clone()), price);
        }
    }

    fn of(&self, provider: Provider, model: &str) -> Option<Price> {
        let held = self.0.lock().unwrap_or_else(|held| held.into_inner());
        held.get(&(provider, model.to_string())).copied()
    }
}

/// The prices a person has set, by `provider:model`, win over the rest.
#[derive(Debug, Clone, Default)]
pub struct Prices {
    pub own: HashMap<String, Price>,
    pub listed: Listed,
}

impl Prices {
    /// Whether what an added service asks for this model is still to be read from
    /// its list.
    pub(crate) fn unread(&self, provider: Provider, model: &str) -> bool {
        matches!(provider, Provider::Custom(_))
            && !self.own.contains_key(&format!("{}:{model}", provider.id()))
            && self.listed.of(provider, model).is_none()
    }

    pub fn of(&self, provider: Provider, model: &str) -> Price {
        if provider.is_local() {
            return p(0.0, 0.0);
        }
        let name = format!("{}:{model}", provider.id());
        if let Some(price) = self.own.get(&name) {
            return *price;
        }
        // A service has its own prices: another company's are not taken for them.
        if matches!(provider, Provider::Custom(_)) {
            return self.listed.of(provider, model).unwrap_or(UNKNOWN);
        }
        // OpenRouter marks the models it gives away with a `:free` tag, and
        // `openrouter/free` answers with one of those.
        let given = model.ends_with(":free") || model == "openrouter/free";
        if provider == Provider::OpenRouter && given {
            return p(0.0, 0.0);
        }
        // OpenRouter names a model by its maker, such as `openai/gpt-5`.
        let bare = model.rsplit('/').next().unwrap_or(model).to_lowercase();
        TABLE
            .iter()
            .filter(|(by, start, _)| {
                (*by == provider || provider == Provider::OpenRouter) && bare.starts_with(start)
            })
            .max_by_key(|(_, start, _)| start.len())
            .map_or(UNKNOWN, |(_, _, price)| *price)
    }

    /// Dollars for this many tokens.
    pub fn cost(&self, provider: Provider, model: &str, input: u64, output: u64) -> f64 {
        let price = self.of(provider, model);
        (input as f64 * price.input + output as f64 * price.output) / 1_000_000.0
    }
}
