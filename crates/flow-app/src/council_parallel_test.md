---
flowagent: 1
name: Oak and Elm cafe outreach test
description: Researches public cafe outreach practices, debates a strategy, cleans sample sites and drafts two fictional emails for approval, with nothing sent.
permissions: [WebSearch, WebFetch]
bindings:
  plan: {card: parallel}
  research_a: {card: search}
  research_b: {card: search}
  combine: {card: parallel}
  strategy: {card: debate}
  clean: {card: assistant, programs: [domains]}
  draft: {card: assistant, skills: [outreach]}
  review: {card: approval}
---
# Oak and Elm cafe outreach test
A small test flow for two fictional cafe leads, Oak and Elm. It researches public cafe outreach best practices in two parallel searches, debates a strategy, runs the installed domains program on sample sites, and drafts two short sample emails. A checkpoint comes before any sending, and nothing is sent.

```flow
nodes:
  - { id: plan, type: split, mode: same, model: haiku, effort: low, prompt: "Research public best practices for outreach to cafes, for two fictional cafe leads named Oak and Elm. Use no real contacts." }
  - { id: research_a, type: agent, model: codex:gpt-6-luna, effort: low, prompt: "Search the web for public best practices on first-contact outreach emails to cafes: tone, length, subject lines and timing. Give short findings with sources." }
  - { id: research_b, type: agent, model: haiku, effort: low, prompt: "Search the web for public best practices on cafe outreach: personalization, offers, follow-ups and etiquette. Give short findings with sources." }
  - { id: combine, type: merge, strategy: combine, model: haiku, effort: low, prompt: "Combine both sets of findings into one short list of cafe outreach best practices, keeping sources." }
  - id: strategy
    type: debate
    participants:
      - { model: codex:gpt-6-luna, effort: low, role: "Advocate for a short, friendly, personalized approach to Oak and Elm" }
      - { model: haiku, effort: low, role: "Skeptic who pushes for respect, clarity and low pressure in the approach to Oak and Elm" }
    max_rounds: 1
    stop: rounds
    judge_model: haiku
    prompt: "Using the research, agree a short outreach strategy for two fictional cafe leads, Oak and Elm."
  - { id: clean, type: agent, model: haiku, effort: low, prompt: "Use the installed domains program. Call its run exactly once with args [] to get the unique sample cafe sites and the UUID. Return the receipt intact and unchanged, including the UUID. Do not call run again." }
  - { id: draft, type: agent, model: codex:gpt-6-luna, effort: low, prompt: "Use the installed outreach skill. Strategy:\n{{strategy.output}}\n\nClean receipt:\n{{clean.output}}\n\nCopy the entire receipt above, including the UUID, verbatim with the skill prefix. Then write two short sample email drafts, one for the fictional lead Oak and one for Elm. Use no real contacts. Do not send anything." }
  - { id: review, type: checkpoint, message: "Review the receipt and the two sample drafts for Oak and Elm. Nothing has been sent and nothing will be sent without your approval." }
  - { id: result, type: output, from: "{{draft.output}}", show: text }
edges:
  - plan -> research_a
  - plan -> research_b
  - research_a -> combine
  - research_b -> combine
  - combine -> strategy
  - strategy -> clean
  - clean -> draft
  - draft -> review
  - review -> result
```
