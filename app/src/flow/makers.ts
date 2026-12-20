// Who made a model, read from its name. OpenRouter writes a model as
// `maker/model`, so the part before the slash says whose it is. Nothing here touches the
// network: a logo is one Noon already ships, and every other maker gets a letter tile.

import type { ProviderId } from "./providers";

/** Names people know a maker by, where the plain word is not it. */
const NAMES: Record<string, string> = {
  "meta-llama": "Meta",
  "x-ai": "xAI",
  mistralai: "Mistral",
  openai: "OpenAI",
  deepseek: "DeepSeek",
  nvidia: "NVIDIA",
  "z-ai": "Z.ai",
  moonshotai: "Moonshot",
  nousresearch: "Nous Research",
  cohere: "Cohere",
  perplexity: "Perplexity",
  microsoft: "Microsoft",
  amazon: "Amazon",
  qwen: "Qwen",
  google: "Google",
  anthropic: "Anthropic",
};

/** Makers whose mark Noon ships as a provider's logo. */
const LOGOS: Record<string, ProviderId> = {
  anthropic: "anthropic",
  openai: "openai",
  google: "gemini",
  deepseek: "deepseek",
  mistralai: "mistral",
};

/** The maker named in front of a model, in lower case; `null` when there is none. */
export function makerOf(id: string): string | null {
  const slash = id.indexOf("/");
  if (slash <= 0) return null;
  const maker = id.slice(0, slash).toLowerCase();
  // Only plain words: a name that could be anything else is not shown as a maker.
  return /^[a-z0-9][a-z0-9._-]*$/.test(maker) ? maker : null;
}

const capital = (word: string) => word.slice(0, 1).toUpperCase() + word.slice(1);

/** How a maker is written on the screen. */
export function makerName(slug: string): string {
  return NAMES[slug] ?? slug.split(/[-_.]+/).filter(Boolean).map(capital).join(" ");
}

/** The provider logo to show for a maker, when Noon has one. */
export function makerLogo(slug: string): ProviderId | null {
  return LOGOS[slug] ?? null;
}

/** The letters on a maker's tile: two for a word, one when the second would be a dash. */
export function monogram(slug: string): string {
  const letters = slug.replace(/[^a-z0-9]/gi, "");
  if (!letters) return "?";
  const first = slug[0]!;
  const second = slug[1] ?? "";
  return /[a-z0-9]/i.test(second) ? capital(first + second) : capital(first);
}

/** A colour (0 to 359) for a maker: the same name always gets the same one. */
export function hueOf(slug: string): number {
  let sum = 7;
  for (const letter of slug) sum = (sum * 31 + letter.charCodeAt(0)) % 3600;
  return Math.floor(sum / 10);
}
