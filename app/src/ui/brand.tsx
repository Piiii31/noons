import anthropic from "../assets/logos/anthropic.svg";
import calendar from "../assets/logos/calendar.svg";
import claude from "../assets/logos/claude.svg";
import codex from "../assets/logos/codex.svg";
import context7 from "../assets/logos/context7.svg";
import deepseek from "../assets/logos/deepseek.svg";
import drive from "../assets/logos/drive.svg";
import figma from "../assets/logos/figma.svg";
import gemini from "../assets/logos/gemini.svg";
import github from "../assets/logos/github.svg";
import gmail from "../assets/logos/gmail.svg";
import groq from "../assets/logos/groq.svg";
import linear from "../assets/logos/linear.svg";
import mistral from "../assets/logos/mistral.svg";
import notion from "../assets/logos/notion.svg";
import ollama from "../assets/logos/ollama.svg";
import openai from "../assets/logos/openai.svg";
import openrouter from "../assets/logos/openrouter.svg";
import playwright from "../assets/logos/playwright.svg";
import sentry from "../assets/logos/sentry.svg";
import slack from "../assets/logos/slack.svg";
import stripe from "../assets/logos/stripe.svg";
import type { Brand } from "../flow/connectors";
import { hueOf, makerLogo, monogram } from "../flow/makers";
import { isService, providerInfo, type ProviderId } from "../flow/providers";
import { Box, Cpu } from "./icons";

/* The logos belong to their owners; see assets/ICONS.md. */
export const LOGOS: Record<Brand, string> = {
  calendar,
  claude,
  context7,
  drive,
  figma,
  github,
  gmail,
  linear,
  notion,
  playwright,
  sentry,
  slack,
  stripe,
};

/** A company's logo, on a tile that stays light so dark marks read in both
 *  themes. The connector's name is always written beside it. */
export function BrandArt({ brand }: { brand: Brand }) {
  return (
    <span className="art art-brand" data-brand={brand} aria-hidden="true">
      <img src={LOGOS[brand]} alt="" draggable={false} />
    </span>
  );
}

/** The logo of each provider that has one. LM Studio and a server of the person's
 *  own have none that is free to use, so they get a plain drawing. */
export const PROVIDER_LOGOS: Partial<Record<ProviderId, string>> = {
  claude,
  gemini,
  codex,
  ollama,
  openai,
  anthropic,
  openrouter,
  deepseek,
  groq,
  mistral,
};

/** A provider's mark, on the same light tile as a connector's. A service the person added
 *  is known by its first letters, like a maker whose logo Noon does not ship. */
export function ProviderArt({ provider }: { provider: ProviderId }) {
  const logo = PROVIDER_LOGOS[provider];
  if (isService(provider)) return <Monogram name={providerInfo(provider).label} data-provider={provider} />;
  return (
    <span className="art art-brand" data-provider={provider} aria-hidden="true">
      {logo ? (
        <img src={logo} alt="" draggable={false} />
      ) : provider === "lmstudio" ? (
        <Box size={15} />
      ) : (
        <Cpu size={15} />
      )}
    </span>
  );
}

/** The mark of whoever made a model, read from its name (`qwen/qwen3-coder`). A maker
 *  whose logo Noon ships gets it on the usual light tile; any other gets its first
 *  letters on a tile of its own colour, the same colour every time. Nothing is fetched. */
export function MakerArt({ maker }: { maker: string }) {
  const logoOf = makerLogo(maker);
  const logo = logoOf ? PROVIDER_LOGOS[logoOf] : undefined;
  if (logo) {
    return (
      <span className="art art-brand" data-maker={maker} aria-hidden="true">
        <img src={logo} alt="" draggable={false} />
      </span>
    );
  }
  return <Monogram name={maker} data-maker={maker} />;
}

/** The first letters of a name on a tile of its own colour, the same colour every time. */
function Monogram({ name, ...data }: { name: string; "data-maker"?: string; "data-provider"?: string }) {
  return (
    <span className="art art-maker" {...data} style={{ "--hue": hueOf(name) } as React.CSSProperties} aria-hidden="true">
      {monogram(name)}
    </span>
  );
}
