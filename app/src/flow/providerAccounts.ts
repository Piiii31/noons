// More than one account for a company that sells its models by key: a work key and a
// personal one, with one in use. Nothing here holds a key.

import type { ProviderAccountRow, ProviderAccountsView } from "../api";
import { PROVIDERS, providerInfo, splitModel, type ProviderId } from "./providers";

/** The providers that sell by key, in the order Settings lists them, with the services the
 *  person added. */
export const keyedProviders = (): ProviderId[] =>
  PROVIDERS.filter((info) => info.needsKey).map((info) => info.id);

export interface ProviderAccountGroup {
  provider: ProviderId;
  label: string;
  active: string | null;
  accounts: ProviderAccountRow[];
}

/** The providers that have at least one account, ready to list. */
export function withAccounts(views: ProviderAccountsView[]): ProviderAccountGroup[] {
  return keyedProviders().flatMap((provider) => {
    const found = accountsOf(views, provider);
    return found && found.accounts.length > 0
      ? [{ provider, label: providerInfo(provider).label, active: found.active, accounts: found.accounts }]
      : [];
  });
}

export function accountsOf(views: ProviderAccountsView[], provider: string): ProviderAccountsView | undefined {
  return views.find((view) => view.provider === provider);
}

/** Names to add in one press. */
const SUGGESTED = ["Work", "Personal", "Team"];

/** The usual names that are not taken yet. */
export function suggestedNames(taken: string[]): string[] {
  const used = taken.map((name) => name.trim().toLowerCase());
  return SUGGESTED.filter((name) => !used.includes(name.toLowerCase()));
}

/**
 * The provider a paused step ran into the limit of, when it sells by key and so can have
 * another account to carry on with. Claude, programs and local models have none.
 */
export function limitProvider(model: string | null | undefined): ProviderId | null {
  if (!model) return null;
  const { provider } = splitModel(model);
  return keyedProviders().includes(provider) ? provider : null;
}
