//! What the person can use right now. A model picks among it for each step, and cannot put
//! a step on what is not there.

use std::collections::BTreeMap;

use flow_runner::{removed, split_model, unix_now, Provider};

use crate::chooser::{provider_of, ranked, usable, Candidate, Connected, Job, Pays, Wishes};
use crate::create::{nearest, offers};
use crate::resting::Resting;
use crate::settings::{ModelCost, Settings};

/// How many of one provider's models are listed, and how many in all.
const PER_PROVIDER: usize = 8;
const MOST_LISTED: usize = 30;

#[derive(Debug, Clone, Default)]
pub struct Offered {
    /// Every model that can be asked now.
    pub models: Vec<Candidate>,
    /// Each usable provider but Claude, by id, with every name on its list. An empty list is
    /// one that is not known, and then a model's name is not checked.
    pub listed: BTreeMap<String, Vec<String>>,
    /// What the person has said about which models to use.
    pub cost: ModelCost,
    pub default_model: Option<String>,
    pub favorites: Vec<String>,
    /// Models at their limit just now.
    pub resting: Resting,
}

impl Offered {
    pub fn of(connected: &Connected, settings: &Settings) -> Self {
        let listed = connected
            .statuses
            .iter()
            .filter(|status| usable(status))
            .filter_map(provider_of)
            .filter(|provider| *provider != Provider::Claude)
            .map(|provider| {
                let names = connected
                    .lists
                    .iter()
                    .filter(|(of, _)| *of == provider)
                    .flat_map(|(_, list)| list)
                    .map(|model| model.id.clone())
                    .collect();
                (provider.id().to_string(), names)
            })
            .collect();
        let wishes = Wishes::of(settings);
        Offered {
            models: crate::chooser::candidates(connected),
            listed,
            cost: wishes.cost,
            default_model: wishes.default_model.map(String::from),
            favorites: wishes.favorites.to_vec(),
            resting: Resting::default(),
        }
    }

    pub(crate) fn ranked(&self, job: Job) -> Vec<Candidate> {
        let wishes = Wishes {
            cost: self.cost,
            default_model: self.default_model.as_deref(),
            favorites: &self.favorites,
        };
        let mut ranked = ranked(&self.models, job, &wishes);
        // One at its limit is still there, after all that can be asked now.
        ranked.sort_by_key(|one| self.is_resting(&one.model));
        ranked
    }

    fn is_resting(&self, model: &str) -> bool {
        self.resting.until(model, unix_now()).is_some()
    }

    /// The best three of all there is, to end a refusal with.
    fn what_is_there(&self) -> String {
        let best: Vec<String> = self
            .ranked(Job::TakeOver)
            .into_iter()
            .take(3)
            .map(|one| one.model)
            .collect();
        match best.is_empty() {
            true => String::new(),
            false => format!(" What is there: {}", best.join(", ")),
        }
    }

    /// Why a step cannot be put on this model, with what is there instead. `None` when it can,
    /// or when that is not known. Claude's own names are not checked.
    pub fn problem(&self, model: &str) -> Option<String> {
        // Before the name is split: one of a provider that is gone would pass for Claude's.
        if let Some(why) = removed(Some(model)) {
            return Some(format!(
                "`{model}` cannot be used. {why}{}",
                self.what_is_there()
            ));
        }
        let target = split_model(Some(model));
        if target.provider == Provider::Claude {
            return None;
        }
        let id = target.provider.id();
        let Some(names) = self.listed.get(id) else {
            let instead = self.what_is_there();
            return Some(format!(
                "`{model}` cannot be used: {id} is not set up here.{instead}"
            ));
        };
        let name = target.model?;
        if names.is_empty() || offers(id, names, &name) {
            return None;
        }
        // Without its maker's name, in case that is what was wrong.
        let own = name.rsplit('/').next().unwrap_or(&name);
        let close = match nearest(names, &name) {
            found if found.is_empty() => nearest(names, own),
            found => found,
        };
        let instead = match close.is_empty() {
            false => {
                let close: Vec<String> = close.iter().map(|one| format!("{id}:{one}")).collect();
                format!(". The closest there: {}", close.join(", "))
            }
            true => {
                let best: Vec<String> = self
                    .ranked(Job::TakeOver)
                    .into_iter()
                    .filter(|one| one.provider == target.provider)
                    .take(3)
                    .map(|one| one.model)
                    .collect();
                match best.is_empty() {
                    true => String::new(),
                    false => format!(". What is there: {}", best.join(", ")),
                }
            }
        };
        Some(format!("`{model}` is not on {id}'s list{instead}"))
    }

    /// What `list_models` answers: the best first for the job, one line each.
    pub fn said(&self, job: Option<&str>, search: Option<&str>) -> String {
        let job = match job {
            Some(said) if !said.to_lowercase().contains("tool") => Job::ReadSkills,
            _ => Job::TakeOver,
        };
        let words: Vec<String> = search
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let matching: Vec<Candidate> = self
            .ranked(job)
            .into_iter()
            .filter(|one| {
                let text = format!("{} {}", one.model, one.name).to_lowercase();
                words.iter().all(|word| text.contains(word))
            })
            .collect();
        let mut per: BTreeMap<&str, usize> = BTreeMap::new();
        let lines: Vec<String> = matching
            .iter()
            .filter(|one| {
                let count = per.entry(one.provider.id()).or_default();
                *count += 1;
                *count <= PER_PROVIDER
            })
            .take(MOST_LISTED)
            .map(|one| match self.is_resting(&one.model) {
                true => format!("{}, at its limit now", line(one)),
                false => line(one),
            })
            .collect();
        if lines.is_empty() {
            return "No model matches. Call list_models without `search` to see what is there."
                .into();
        }
        let mut said = format!(
            "What a step's `model` can name, the best first for this job:\n{}",
            lines.join("\n")
        );
        let more = matching.len() - lines.len();
        if more > 0 {
            said.push_str(&format!(
                "\n{more} more: give `search` to find one by name."
            ));
        }
        said
    }
}

fn line(one: &Candidate) -> String {
    let pays = match (one.pays, one.price) {
        (Pays::Free, _) => "free".to_string(),
        (Pays::Local, _) => "on this computer".to_string(),
        (Pays::Plan, _) => "part of a plan the person has".to_string(),
        (Pays::PerUse, Some(price)) => format!("${price} a million tokens"),
        (Pays::PerUse, None) => "paid by use".to_string(),
    };
    let tools = match one.tools {
        Some(true) => ", uses tools",
        Some(false) => ", no tools",
        None => "",
    };
    let reads = one
        .context
        .map(|room| format!(", reads {}k", room / 1000))
        .unwrap_or_default();
    // `opus` alone does not tell which version it is today.
    let named = match one.provider == Provider::Claude && one.name != one.model {
        true => format!(" ({})", one.name),
        false => String::new(),
    };
    format!("- {}{named}: {pays}{tools}{reads}", one.model)
}

#[cfg(test)]
mod tests {
    use flow_runner::unix_now;

    use super::*;

    #[test]
    fn the_list_of_models_says_who_is_at_its_limit() {
        let one = |model: &str| Candidate {
            model: model.into(),
            provider: split_model(Some(model)).provider,
            name: model.into(),
            pays: Pays::Free,
            tools: Some(true),
            context: None,
            price: None,
        };
        let offered = Offered {
            models: vec![one("openrouter:a/one"), one("openrouter:b/two")],
            ..Default::default()
        };
        offered.resting.put("openrouter:a/one", unix_now() + 3600);
        let said = offered.said(None, None);
        assert!(
            said.contains("- openrouter:a/one: free, uses tools, at its limit now"),
            "{said}"
        );
        // The one that can be asked comes first.
        assert!(
            said.find("b/two").unwrap() < said.find("a/one").unwrap(),
            "{said}"
        );
    }
}
