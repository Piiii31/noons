import { afterEach, describe, expect, test } from "vitest";
import { isService, joinModel, providerInfo, PROVIDERS, splitModel } from "./providers";
import { keyedProviders } from "./providerAccounts";
import { PROVIDER_GROUPS } from "./providerState";
import { DEFAULTS, type Settings } from "./settings";
import { addService, removeService, serviceName, setServices, withoutService } from "./services";

const inferway = { name: "inferway", label: "Inferway", address: "https://api.inferway.ai/v1" };
const together = { name: "together-ai", label: "Together AI", address: "https://api.together.xyz/v1" };

afterEach(() => setServices([]));

describe("a service the person added", () => {
  test("is a provider of its own in a model name, whether it is here or not", () => {
    expect(splitModel("custom.inferway:qwen/qwen4-35b-a3b")).toEqual({
      provider: "custom.inferway",
      model: "qwen/qwen4-35b-a3b",
    });
    expect(joinModel("custom.inferway", "a/b")).toBe("custom.inferway:a/b");
    expect(splitModel("custom.:x").provider).toBe("claude");
    expect(splitModel("custom.a b:x").provider).toBe("claude");
    expect(isService("custom.inferway")).toBe(true);
    expect(isService("openrouter")).toBe(false);
    // One that is not added here still has a name to show.
    expect(providerInfo("custom.gone").label).toBe("gone");
  });

  test("stands with the others once added, in the order given", () => {
    setServices([inferway, together]);
    expect(providerInfo("custom.inferway")).toMatchObject({
      label: "Inferway",
      reach: "server",
      local: false,
      needsKey: true,
    });
    const withKey = PROVIDER_GROUPS.find((group) => group.id === "cloud")!.members.map((info) => info.id);
    expect(withKey.slice(-2)).toEqual(["custom.inferway", "custom.together-ai"]);
    expect(keyedProviders()).toContain("custom.together-ai");

    setServices([together]);
    expect(PROVIDERS.map((info) => info.id)).not.toContain("custom.inferway");
    expect(PROVIDERS.filter((info) => info.id === "custom.together-ai")).toHaveLength(1);
  });

  test("gets its word from what the person calls it", () => {
    expect(serviceName("Inferway", [])).toBe("inferway");
    expect(serviceName("  Together AI! ", [])).toBe("together-ai");
    expect(serviceName("Ünïco — 2", [])).toBe("unico-2");
    expect(serviceName("???", [])).toBe("service");
    expect(serviceName("x".repeat(60), [])).toHaveLength(40);
    // Another service whose word is the same.
    expect(serviceName("Together-AI", [together])).toBe("together-ai-2");
  });

  test("cannot be added twice, or with no name", () => {
    expect(() => serviceName("inferway", [inferway])).toThrow("already have");
    expect(() => serviceName("   ", [])).toThrow("name");
  });

  test("takes what names it along when it is removed", () => {
    const settings = {
      ...DEFAULTS,
      services: [inferway, together],
      defaultModel: "custom.inferway:a/b",
      readingModel: "custom.inferway:a/b",
      favoriteModels: ["custom.inferway:a/b", "sonnet"],
      providerModels: { "custom.inferway": ["a/b"], ollama: ["m"] },
      providerAddresses: { "custom.inferway": "https://eu.inferway.ai/v1" },
    };
    expect(withoutService(settings, "custom.inferway")).toEqual({
      services: [together],
      defaultModel: DEFAULTS.defaultModel,
      readingModel: null,
      favoriteModels: ["sonnet"],
      providerModels: { ollama: ["m"] },
      providerAddresses: {},
    });
  });
});

/** The calls in the order they happen, with a save that takes a moment, as a real one does. */
function work(wrong?: string) {
  const did: string[] = [];
  const saved: Partial<Settings>[] = [];
  return {
    did,
    saved,
    deps: {
      checkAddress: async (id: string, address: string) => {
        did.push(`check ${id}`);
        return `${address}/v1`;
      },
      saveKey: async (id: string) => void did.push(`key ${id}`),
      dropKeys: async (id: string) => void did.push(`drop ${id}`),
      save: (patch: Partial<Settings>) =>
        new Promise<void>((done) =>
          setTimeout(() => {
            saved.push(patch);
            did.push("saved");
            done();
          }, 5),
        ),
      look: async () => void did.push("look"),
      models: async (id: string) => {
        did.push(`models ${id}`);
        if (wrong) throw wrong;
        return ["a/b"];
      },
    },
  };
}

describe("adding and removing a service", () => {
  const typed = { label: " My Gateway ", address: "https://g.example", key: "k" };

  test("asks about it only once it is saved", async () => {
    const { did, saved, deps } = work();
    const added = await addService(typed, DEFAULTS, deps);
    expect(did).toEqual([
      "check custom.my-gateway",
      "key custom.my-gateway",
      "saved",
      "look",
      "models custom.my-gateway",
      "saved",
    ]);
    expect(saved[0]!.services).toEqual([
      { name: "my-gateway", label: "My Gateway", address: "https://g.example/v1" },
    ]);
    expect(saved[1]!.providerModels).toEqual({ "custom.my-gateway": ["a/b"] });
    expect(added).toEqual({ id: "custom.my-gateway", label: "My Gateway", found: 1, wrong: null });
  });

  test("keeps a service whose list cannot be read, and says what was said", async () => {
    const { deps } = work("refused");
    expect(await addService(typed, DEFAULTS, deps)).toMatchObject({ found: 0, wrong: "refused" });
  });

  test("takes the keys first, then what names it, then looks again", async () => {
    const { did, saved, deps } = work();
    await removeService("custom.inferway", { ...DEFAULTS, services: [inferway] }, deps);
    expect(did).toEqual(["drop custom.inferway", "saved", "look"]);
    expect(saved[0]!.services).toEqual([]);
  });
});
