// Services the person added: any server that speaks the OpenAI way, such as
// another gateway to many models. Noon reads the rest (models, prices, what each
// can do) from the service's own list.

import { isService, providerOf, setServices, type ProviderId, type Service } from "./providers";
import { DEFAULTS, type Settings } from "./settings";

export { isService, setServices, type Service } from "./providers";

const LONGEST = 40;

const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

/** The word a new service is written with in a model name, made from what the person calls it. */
export function serviceName(label: string, services: Service[]): string {
  if (!label.trim()) throw new Error("Give the service a name.");
  if (services.some((one) => same(one.label, label))) {
    throw new Error(`You already have a service called ${label.trim()}.`);
  }
  const plain = label
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+/, "")
    .slice(0, LONGEST)
    .replace(/-+$/, "");
  const word = plain && isService(`custom.${plain}`) ? plain : "service";
  const taken = new Set(services.map((one) => one.name));
  let name = word;
  for (let next = 2; taken.has(name); next += 1) {
    name = `${word.slice(0, LONGEST - String(next).length - 1)}-${next}`;
  }
  return name;
}

/** What to save when a service is removed: it, and everything that names one of its models. */
export function withoutService(settings: Settings, id: string): Partial<Settings> {
  const gone = (model: string | null) => model !== null && providerOf(model) === id;
  const without = <T,>(record: Record<string, T>) =>
    Object.fromEntries(Object.entries(record).filter(([key]) => key !== id));
  return {
    services: settings.services.filter((one) => `custom.${one.name}` !== id),
    defaultModel: gone(settings.defaultModel) ? DEFAULTS.defaultModel : settings.defaultModel,
    readingModel: gone(settings.readingModel) ? null : settings.readingModel,
    favoriteModels: settings.favoriteModels.filter((model) => !gone(model)),
    providerModels: without(settings.providerModels),
    providerAddresses: without(settings.providerAddresses),
  };
}

/** What adding and removing a service need of the app. */
export interface ServiceWork {
  checkAddress: (id: ProviderId, address: string) => Promise<string>;
  saveKey: (id: ProviderId, key: string) => Promise<unknown>;
  dropKeys: (id: ProviderId) => Promise<unknown>;
  /** Saves the settings, and is done when they are on disk. */
  save: (patch: Partial<Settings>) => Promise<unknown> | void;
  /** Reads again what the providers are like. */
  look: () => Promise<unknown>;
  models: (id: ProviderId) => Promise<string[]>;
}

export interface Added {
  id: ProviderId;
  label: string;
  /** How many models its list has. */
  found: number;
  /** Why the list could not be read, when it could not. */
  wrong: string | null;
}

export async function addService(
  typed: { label: string; address: string; key: string },
  settings: Settings,
  work: ServiceWork,
): Promise<Added> {
  const label = typed.label.trim();
  const name = serviceName(label, settings.services);
  const id: ProviderId = `custom.${name}`;
  // Both are checked and kept before the service is listed, so that a wrong one adds nothing.
  const address = await work.checkAddress(id, typed.address);
  await work.saveKey(id, typed.key);
  const services = [...settings.services, { name, label, address }];
  setServices(services);
  // Waited for: what is asked next is answered from the file.
  await work.save({ services });
  await work.look();
  // Its list says at once whether it answers, and what there is.
  try {
    const found = await work.models(id);
    await work.save({ providerModels: { ...settings.providerModels, [id]: found } });
    return { id, label, found: found.length, wrong: null };
  } catch (error) {
    return { id, label, found: 0, wrong: String(error) };
  }
}

export async function removeService(id: ProviderId, settings: Settings, work: ServiceWork): Promise<void> {
  await work.dropKeys(id);
  await work.save(withoutService(settings, id));
  await work.look();
}
