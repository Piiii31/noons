// Who answers a step. A model name in a flow can start with the provider and a
// colon, such as `gemini:2.5-pro`. A name without one is Claude, so a flow
// written before providers existed means what it did. The Rust side holds the
// same table (`flow-runner/src/provider.rs`), with the addresses.

export type ProviderId =
  | "claude"
  | "gemini"
  | "hermes"
  | "agy"
  | "codex"
  | "ollama"
  | "lmstudio"
  | "local"
  | "openai"
  | "anthropic"
  | "openrouter"
  | "deepseek"
  | "groq"
  | "mistral"
  /** A service the person added. */
  | `custom.${string}`;

/** A service the person added, as Settings keeps it. Its key is in the keychain. */
export interface Service {
  /** The word after `custom.` in a model name. */
  name: string;
  /** What the person calls it. */
  label: string;
  address: string;
}

export interface ProviderInfo {
  id: ProviderId;
  label: string;
  /** A program on this computer with its own sign-in, or a server Noon talks to. */
  reach: "program" | "server";
  /** Runs on this computer, so a step costs nothing. */
  local: boolean;
  /** Cannot be used without a key. */
  needsKey: boolean;
  /** One line for the settings page and the model picker. */
  about: string;
  /** A model name to show as an example. */
  example: string;
}

export const PROVIDERS: ProviderInfo[] = [
  {
    id: "claude",
    label: "Claude",
    reach: "program",
    local: false,
    needsKey: false,
    about: "Claude Code, with your own sign-in",
    example: "sonnet",
  },
  {
    id: "gemini",
    label: "Gemini",
    reach: "program",
    local: false,
    needsKey: false,
    about: "Google's Gemini CLI, with your own Google AI Studio key",
    example: "gemini-2.5-pro",
  },
  {
    id: "agy", label: "Antigravity CLI", reach: "program", local: false, needsKey: false,
    about: "Google Antigravity CLI with your own account", example: "gemini-3.5-flash",
  },
  {
    id: "hermes", label: "Hermes Agent", reach: "program", local: false, needsKey: false,
    about: "Use the model and provider configured in Hermes", example: "default",
  },
  {
    id: "codex",
    label: "Codex",
    reach: "program",
    local: false,
    needsKey: false,
    about: "OpenAI's Codex CLI, with your own sign-in",
    example: "gpt-5-codex",
  },
  {
    id: "ollama",
    label: "Ollama",
    reach: "server",
    local: true,
    needsKey: false,
    about: "Models running on this computer. Free",
    example: "llama3.1:8b",
  },
  {
    id: "lmstudio",
    label: "LM Studio",
    reach: "server",
    local: true,
    needsKey: false,
    about: "Models running on this computer in LM Studio. Free",
    example: "qwen2.5-7b-instruct",
  },
  {
    id: "local",
    label: "Other local server",
    reach: "server",
    local: true,
    needsKey: false,
    about: "llama.cpp, vLLM or any server that speaks the OpenAI way. Free",
    example: "my-model",
  },
  {
    id: "openai",
    label: "OpenAI",
    reach: "server",
    local: false,
    needsKey: true,
    about: "OpenAI models with your API key",
    example: "gpt-5",
  },
  {
    id: "anthropic",
    label: "Anthropic API",
    reach: "server",
    local: false,
    needsKey: true,
    about: "Claude models with an API key, without Claude Code",
    example: "claude-sonnet-5-6",
  },
  {
    id: "openrouter",
    label: "OpenRouter",
    reach: "server",
    local: false,
    needsKey: true,
    about: "Hundreds of models with one key",
    example: "anthropic/claude-sonnet-4",
  },
  {
    id: "deepseek",
    label: "DeepSeek",
    reach: "server",
    local: false,
    needsKey: true,
    about: "DeepSeek models with your API key",
    example: "deepseek-chat",
  },
  {
    id: "groq",
    label: "Groq",
    reach: "server",
    local: false,
    needsKey: true,
    about: "Fast open models with your API key",
    example: "llama-3.3-70b-versatile",
  },
  {
    id: "mistral",
    label: "Mistral",
    reach: "server",
    local: false,
    needsKey: true,
    about: "Mistral models with your API key",
    example: "mistral-large-latest",
  },
];

const byId = new Map(PROVIDERS.map((provider) => [provider.id, provider]));
const BUILT_IN = PROVIDERS.length;

/** The same words the Rust side takes for a service's name. */
const SERVICE_WORD = /^custom\.[a-z0-9][a-z0-9-]{0,39}$/;

/** Whether this is the word for a service the person added. */
export const isService = (id: string): boolean => SERVICE_WORD.test(id);

const serviceInfo = (id: ProviderId, label: string): ProviderInfo => ({
  id,
  label,
  reach: "server",
  local: false,
  needsKey: true,
  about: "A service you added",
  example: "model-name",
});

/** Puts the person's services beside the providers Noon knows, in the order they were added. */
export function setServices(services: Service[]): void {
  for (const gone of PROVIDERS.splice(BUILT_IN)) byId.delete(gone.id);
  for (const service of services) {
    const id: ProviderId = `custom.${service.name}`;
    if (!isService(id) || byId.has(id)) continue;
    const info = serviceInfo(id, service.label.trim() || service.name);
    PROVIDERS.push(info);
    byId.set(id, info);
  }
}

/** A flow can name a service that is not added here: it is still shown by its word. */
export const providerInfo = (id: ProviderId): ProviderInfo =>
  byId.get(id) ?? serviceInfo(id, id.replace(/^custom\./, ""));

export interface Target {
  provider: ProviderId;
  /** Empty means the provider's own default. */
  model: string;
}

/** Splits `provider:model`. Only the first colon counts, so `llama3.1:8b` keeps its tag. */
export function splitModel(name: string | undefined): Target {
  const text = (name ?? "").trim();
  const at = text.indexOf(":");
  if (at > 0) {
    const word = text.slice(0, at).toLowerCase();
    if (byId.has(word as ProviderId) || isService(word)) {
      return { provider: word as ProviderId, model: text.slice(at + 1).trim() };
    }
  }
  return { provider: "claude", model: text };
}

/** What a flow stores: the model alone for Claude, else with its provider. */
export function joinModel(provider: ProviderId, model: string): string {
  const name = model.trim();
  return provider === "claude" ? name : `${provider}:${name}`;
}

export const providerOf = (name: string | undefined): ProviderId => splitModel(name).provider;

/** Whether a step on this model costs nothing to run. */
export const isFree = (name: string | undefined): boolean => providerInfo(providerOf(name)).local;

/** A model as it was remembered between starts: empty, so that the usual one is used, when
 *  it is not a name or its provider is one Noon no longer has. */
export function keptModel(saved: unknown): string {
  return typeof saved === "string" && !/^\s*opencode\s*:/i.test(saved) ? saved : "";
}
