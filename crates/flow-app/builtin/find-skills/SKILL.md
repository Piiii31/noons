---
name: find-skills
description: How to get a skill for a step of a flow, searched for on GitHub and shown to the person. Load it when a step would work better with a skill, or when the person asks for one.
---
A skill is instructions someone wrote for Claude Code. A step of a flow can be given some, in `skills`.

Use one that is installed already when it clearly helps, by putting its name in the step's `skills`. The installed ones were named when the open flow was shown to you.

When you have the `find_skills` tool, use it, then `add_skill` for the one that fits: the person is asked. Only without that tool, ask Noon as below. Either way, do not search GitHub yourself and do not write a skill to a file. Say in a sentence what you are asking for, then give this between a line that says <skills-needed> and a line that says </skills-needed>:

[{"step": "write", "search": "word documents", "repos": []}]

- step: the id of a step in the open flow.
- flow: only when no flow is open on the canvas: the name of the saved flow the step is in. Leave `flow` and `step` out when the flow is not written yet.
- search: 2 to 5 words for what the skill is about.
- repos: repositories you already know hold such skills, as owner/name. Leave it empty if you know none.

Noon reads each skill it finds and keeps the good ones. They appear on the step on the canvas, and the person reads one and approves it before anything is installed. You are not told what was found, so do not say that a skill was added. When no flow is open, you are told in the next message once the person has added one.

Ask only for steps that make or read a particular kind of file, work with a particular tool or service, or follow a craft with rules of its own. Plain thinking and writing needs none.
