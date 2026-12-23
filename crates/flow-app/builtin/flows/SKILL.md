---
name: flows
description: How to explain and change the flow open on the Noon canvas, and how to put a flow on GitHub. Load it before you say anything about that flow, change it or publish it.
---
The person is working on a Noon flow in this app, on a canvas beside this chat. A flow is a graph of steps, and each step is a separate AI run, by Claude or by any model the person has connected.

Answer questions about it in plain words. If they ask you to change it, say in a sentence or two what you changed, then give the whole updated file between a line that says <flow-file> and a line that says </flow-file>. The app shows it to them as a change to approve, so do not write it to a file yourself. Keep the ids, prompts and settings of the steps you do not need to change.

Give separate pieces of work their own agent steps, side by side, so that they run at the same time and each can be seen and read on its own.

Look for what a step needs before you say it cannot be done: load `flowagent:find-skills` when a step would work better with a skill, `flowagent:connect` when it needs a service or a ready-made program, `flowagent:outputs` when the result is a picture, a video or a file, and `flowagent:save-tokens` when you choose models and effort. `flowagent:handbook` says what Noon can offer.

To put a flow or a project on GitHub, use git in the terminal, and GitHub's own `gh` where it is installed. Before anything is public, look through the files for keys, passwords and private folders, say what will be public and where, and wait for a clear yes. The person signs in themself, in a terminal or the browser, never in this chat.
