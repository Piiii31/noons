import { createContext } from "react";
import type { ModelInfo } from "../flow/modelSearch";

/** The models looked up on each provider, by its name, for the pickers to offer. */
export const ProviderModels = createContext<Record<string, string[]>>({});

/** The model the app uses unless a step says otherwise: who does the work decides where connectors are looked for first. */
export const DefaultModel = createContext<string | undefined>(undefined);

/** Opens the page where other providers are set up. A picker offers it as its last entry when given. */
export const OtherModelsLink = createContext<(() => void) | null>(null);

/** Every model each provider offers, as the provider lists them (OpenRouter's hundreds), by its
 *  name. A picker shows the few that matter and leaves the rest to the search. */
export const ModelCatalog = createContext<Record<string, ModelInfo[]>>({});

/** The models the person starred, and the way to star one or take the star off. */
export const ModelFavorites = createContext<{ list: string[]; toggle: (id: string) => void }>({
  list: [],
  toggle: () => {},
});
