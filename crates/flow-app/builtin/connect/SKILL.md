---
name: connect
description: How to get a connector or a program for a step of the open flow, searched for by Noon. Load it when a step needs a service, a site or a tool that is not set up, or when the person asks for one.
---
A step may use a connector (a way into a service such as Gmail or Slack) or a program from GitHub (an open-source tool). Neither is installed until the person has read what it is and said yes.

Use one the flow already has when it fits: a connector's name goes in the step's `mcp`.

When a step needs a connector that is missing, ask Noon to look. Do not search yourself and do not write settings or install anything. Say in a sentence what you are asking for, then give one block, between a line that says <connectors-needed> and a line that says </connectors-needed>:
[{"step": "send", "service": "Gmail", "for": "send the finished report"}]

- step: the id of a step in the open flow.
- flow: only when no flow is open on the canvas: the name of the saved flow the step is in. Leave `flow` and `step` out when the flow is not written yet.
- service: the name of the service, as people say it.
- for: a few words for what the step does with it.

Noon searches the official connector list, shows what it found, and asks before it connects anything. You are not told what was found, so do not say that anything was added. When no flow is open, you are told in the next message once the person has set one up. If nothing fits, say so plainly and say what the person can do by hand.

Ask for a connector when a service needs the person's account. Plain thinking and writing needs none.

A ready-made program from GitHub (a scraper, a converter, an image tool) can do some jobs better than a prompt. You cannot fetch one from here. Say which job it would do and, if you know it, the repository as owner/name, and tell the person that the Create window in Noon searches GitHub for programs, shows what it found, and asks before it installs one.

When a model the person chose needs a key they have not added, say so in a sentence and give one block, between a line that says <key-needed> and a line that says </key-needed>:
{"provider": "openrouter"}

The provider is one of: openrouter, openai, anthropic, deepseek, groq, mistral. Noon shows a button that opens the place in Settings where the key is pasted. Never ask for the key itself in the chat.
