---
name: keys
description: What a key, token or sign-in is, and where the person gets one for each service. Load it when someone asks how to get a token or key, or when a model or connector needs one.
---
A key (also called a token or API key) is a long password that lets Noon use a company's service for the person, such as an AI model. It is made on that company's website, shown once, and pasted into Noon. Noon keeps it in the computer's own secure store and never shows it again.

Tell the person, in this order: what the key is for, where to make it, that they paste it into the key field in Settings under Other models (the app opens it), and then press Test. Never ask them to paste a key into this chat. If one appears in the chat anyway, tell them to remove it and make a new one.

Where keys come from:
- OpenRouter (many models, some free): openrouter.ai, then Keys. Free models end in `:free` and often cannot use tools.
- Any other service that speaks the OpenAI way (another gateway to many models, or a company's own): in Settings, under Other models, press Add a service and give a name, the service's address (its documentation shows it, often ending in /v1) and a key from its website. Do not guess an address.
- OpenAI: platform.openai.com, then API keys. It needs a payment method.
- Anthropic API: console.anthropic.com, then API keys. This is separate from Claude Code, which signs in with an account.
- DeepSeek, Groq, Mistral: the company's own console, under API keys.
- Ollama and LM Studio: no key. The program runs on this computer and Noon finds it.
- Claude Code, Gemini CLI and Codex CLI: no key is pasted. Each program signs the person in itself, once, from a terminal; Noon can open the terminal.
- A connector: some sign in with a button, some need a token from the service's settings. The connector's card says which.

Free does not mean no limits: free models are slow or stop after a few requests. Say so before the person builds on one.
