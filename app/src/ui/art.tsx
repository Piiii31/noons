import { brandOf } from "../flow/connectors";
import { tileTone } from "../flow/labels";
import { family as familyOf, type Family } from "../flow/models";
import { makerOf } from "../flow/makers";
import { isService, type ProviderId, splitModel } from "../flow/providers";
import { BrandArt, LOGOS, MakerArt, ProviderArt } from "./brand";
import { Plug } from "./icons";

/* What stands for a thing picked from a list. The name is always written
   beside it. */

/** Claude's mark, with an edge in its own colour for each family of model. */
export function ModelArt({ family }: { family: Family }) {
  return (
    <span className="art art-model" data-family={family} aria-hidden="true">
      <img src={LOGOS.claude} alt="" draggable={false} />
    </span>
  );
}

/** Whether a provider carries other makers' models and writes them as `maker/model`: OpenRouter,
 *  and any service the person added. */
const carries = (provider: string) => provider === "openrouter" || isService(provider);

/** The mark of whoever answers a model name: Claude's own, or the provider's. On a
 *  provider that carries other makers' models, the maker of the model (Qwen, Google). */
export function ModelMark({ model }: { model: string | undefined }) {
  const { provider, model: name } = splitModel(model);
  if (provider === "claude") return <ModelArt family={familyOf(model)} />;
  const maker = carries(provider) ? makerOf(name) : null;
  return maker ? <MakerArt maker={maker} /> : <ProviderArt provider={provider as ProviderId} />;
}

/** A skill is known by its first letter, each in its own colour. A connector
 *  shows its company's logo when its settings prove whose it is, else a plug. */
export function NameArt({ name, plug, config }: { name: string; plug?: boolean; config?: unknown }) {
  const brand = brandOf(config);
  if (brand) return <BrandArt brand={brand} />;
  return (
    <span className="art art-name" data-tone={tileTone(name)} aria-hidden="true">
      {plug ? <Plug size={15} /> : name.slice(0, 1).toUpperCase()}
    </span>
  );
}
