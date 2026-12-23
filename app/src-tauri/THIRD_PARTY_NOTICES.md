# External programs used by Noon

Noon can invoke software installed separately on your computer. These integrations use your local configuration and can consume a subscription allowance or incur charges under the account you configure. Consult each provider's terms before connecting. The names identify compatible programs and imply no endorsement.

- [Claude Code](https://code.claude.com/docs/en/legal-and-compliance) uses stream-json. Claude permission requests and Noon approvals.
- [Codex CLI](https://github.com/openai/codex/blob/main/LICENSE) uses exec --json. CLI sandbox and Noon tool approvals.
- [Gemini CLI](https://github.com/google-gemini/gemini-cli/blob/main/docs/resources/tos-privacy.md) uses stream-json. CLI defaults and Noon tool approvals.
- [Hermes Agent](https://github.com/NousResearch/hermes-agent) uses acp. Interactive ACP allow-once or deny.
- [Antigravity CLI](https://antigravity.google/) uses acp. Interactive ACP allow-once or deny.
- Graphify uses extract and query. Approval per project and executable path.
- [Obscura](https://github.com/h4ckf0r0day/obscura) uses mcp. Apache License 2.0. Noon asks once per chat, and for each address nobody typed or found.
- [Playwright MCP](https://github.com/microsoft/playwright-mcp) uses mcp. Apache License 2.0. Noon asks once per chat, and for each address nobody typed or found.
- [Freefall](https://github.com/walidboulanouar/freefall) uses command line and a local model endpoint. MIT License. Noon asks for each app and company, and every time for what cannot be taken back.

Graphify is optional. Verify the origin and version of your installation before enabling it. An approved project search can write a local index and share relevant excerpts with your selected agent.

Obscura and Playwright MCP are added only when you press Install in Settings, under Web and apps. Noon downloads one fixed version of each, from GitHub and from npm, and checks it against a known checksum. A web search goes through Obscura to api.keenable.ai.

Freefall is a preview that you install yourself. Noon works with it on Windows, and starts it only when you switched it on in Settings, for one task in one app at a time, and gives it no key of yours: it is lent the model of the chat or the step.

## Code from others in Noon

Noon works in apps on Linux with crates/flow-app/src/reach/atspi.rs. Parts of that file come from [Freefall](https://github.com/walidboulanouar/freefall) (clients/linux/src/atspi.rs, atspi_dbus.rs and ax.rs, commit e96ce3ed22), under this license:

> MIT License
>
> Copyright (c) 2026 Freefall contributors
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

## Distribution

These programs are independently supplied. Noon does not include their executables, login credentials or a grant to redistribute them. The accompanying agent-policy.json records the scope of each integration. A null review date indicates that distribution review remains open. Runtime detection reports the version installed on each machine.

This notice covers the external programs and the code above. It does not constitute a dependency license audit.
