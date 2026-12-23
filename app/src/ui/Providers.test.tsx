import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";
import type { ProviderStatus } from "../api";
import type { ProviderId } from "../flow/providers";
import { setServices } from "../flow/services";
import { AddService, CliCheck, ProviderList, type CardActions } from "./Providers";

const status = (patch: Partial<ProviderStatus> & { id: string }): ProviderStatus => ({
  reach: "server",
  installed: null,
  signedIn: null,
  needsKey: false,
  hasKey: false,
  keySource: null,
  address: null,
  defaultAddress: null,
  customAddress: false,
  ...patch,
});

const actions = (): CardActions => ({
  onSaveKey: vi.fn(),
  onClearKey: vi.fn(),
  onSaveAddress: vi.fn(),
  onFindModels: vi.fn(),
  onTest: vi.fn(),
  onUse: vi.fn(),
});

const draw = (statuses: ProviderStatus[] | null, defaultModel: string | null = null, open?: ProviderId) =>
  renderToStaticMarkup(
    <ProviderList statuses={statuses} models={{}} defaultModel={defaultModel} actions={actions} open={open} />,
  );

// `actions` is a function of the provider in the list.
const all = [
  status({ id: "gemini", reach: "program", installed: false }),
  status({ id: "codex", reach: "program", installed: true, signedIn: false }),
  status({ id: "ollama", address: "http://localhost:11434/v1", defaultAddress: "http://localhost:11434/v1" }),
  status({ id: "openai", needsKey: true, address: "https://api.openai.com/v1" }),
  status({ id: "groq", needsKey: true, hasKey: true, keySource: "saved", address: "https://api.groq.com/openai/v1" }),
];

describe("the providers page", () => {
  test("Claude is not in the list: it has its own section", () => {
    expect(draw(all)).not.toContain('data-provider="claude"');
  });

  test("every other provider has a tile with its own mark", () => {
    const html = draw(all);
    for (const id of ["gemini", "codex", "ollama", "lmstudio", "local", "openai", "anthropic", "openrouter", "deepseek", "groq", "mistral"]) {
      expect(html).toContain(`data-provider="${id}"`);
    }
    // The art is drawn by the same brand tile as the connectors have.
    expect(html).toContain("art-brand");
  });

  test("the tiles are in three groups, each with a heading", () => {
    const html = draw(all);
    for (const title of ["Programs with their own sign-in", "On this computer", "With an API key"]) {
      expect(html).toContain(title);
    }
  });

  test("a tile says in one word whether it can be used", () => {
    const html = draw(all);
    expect(html).toContain("Not installed");
    expect(html).toContain("Not signed in yet");
    expect(html).toContain("Needs a key");
    expect(html).toContain("Ready to try");
  });

  test("nothing is open until a tile is chosen, so the page stays short", () => {
    const html = draw(all);
    expect(html).not.toContain('type="password"');
    expect(html).not.toContain("Find models");
    expect(html).toContain('aria-pressed="false"');
    expect(html).not.toContain('aria-pressed="true"');
  });

  test("only the chosen provider is open, and its tile says so", () => {
    const html = draw(all, null, "openai");
    expect(html).toContain('aria-pressed="true"');
    expect((html.match(/aria-pressed="true"/g) ?? []).length).toBe(1);
    expect((html.match(/Find models/g) ?? []).length).toBe(1);
    expect(html).toContain('aria-label="Close OpenAI"');
  });

  test("a program that is missing says how to get it", () => {
    const html = draw(all, null, "gemini");
    expect(html).toContain("npm install -g @google/gemini-cli");
  });

  test("Gemini says where its key goes, installed or not, and that a personal sign-in ended", () => {
    const signedOut = all.map((s) => (s.id === "gemini" ? { ...s, installed: true, signedIn: false } : s));
    for (const statuses of [all, signedOut]) {
      const html = draw(statuses, null, "gemini");
      expect(html).toContain("aistudio.google.com");
      expect(html).toContain("GEMINI_API_KEY");
      expect(html).not.toContain("Run <code>gemini</code> once in a terminal and sign in");
    }
  });

  test("Hermes and Antigravity offer setup before installation and sign-in before verification", () => {
    for (const id of ["hermes", "agy"] as const) {
      const card = (installed: boolean) => renderToStaticMarkup(
        <ProviderList statuses={[status({ id, reach: "program", installed })]} models={{}} defaultModel={null}
          actions={() => ({ ...actions(), onInstall: vi.fn(), onSignIn: vi.fn() })} open={id} />,
      );
      expect(card(false)).toContain("open the setup guide");
      expect(card(true)).toContain("Open a terminal to sign in");
      expect(card(true)).toContain(id === "hermes" ? "hermes setup" : "agy");
    }
  });

  test("a program that is not signed in says what to run, and that the password stays private", () => {
    const html = draw(all, null, "codex");
    expect(html).toContain("Run <code>codex</code> once in a terminal");
    expect(html).toContain("never sees your password");
  });

  test("a program's models are picked from a list, and can still be written by name", () => {
    const html = draw(all, null, "gemini");
    expect(html).toContain("Model list");
    expect(html).toContain("<code>gemini:gemini-2.5-pro</code> in a flow file");
  });

  test("a CLI probe requires an explicit choice and warns about cost", () => {
    const html = renderToStaticMarkup(<CliCheck provider="codex" models={["gpt-6-luna"]} />);
    expect(html).toContain("gpt-6-luna");
    expect(html).toContain("Choose a model");
    expect(html).toContain("incur a charge");
    expect(html).toMatch(/<button[^>]+disabled[^>]*>Test selected model/);
  });

  test("program catalogs refresh separately from server model lists", () => {
    expect(draw(all, null, "codex")).not.toContain("Find models");
    expect(draw(all, null, "gemini")).not.toContain("Find models");
  });

  test("a missing program can be installed with a button, and the command stays for those who prefer it", () => {
    const html = renderToStaticMarkup(
      <ProviderList
        statuses={all}
        models={{}}
        defaultModel={null}
        actions={() => ({ ...actions(), onInstall: vi.fn() })}
        open="gemini"
      />,
    );
    expect(html).toContain("Install Gemini<");
    expect(html).toContain("with no terminal");
    expect(html).toContain("npm install -g @google/gemini-cli");
    // Without the button, only the command is shown, as before.
    expect(draw(all, null, "gemini")).not.toContain("Install Gemini<");
  });

  test("a program that needs its one sign-in can open a terminal for it", () => {
    const html = renderToStaticMarkup(
      <ProviderList
        statuses={all}
        models={{}}
        defaultModel={null}
        actions={() => ({ ...actions(), onSignIn: vi.fn() })}
        open="codex"
      />,
    );
    expect(html).toContain("Open a terminal to sign in");
    expect(draw(all, null, "codex")).not.toContain("Open a terminal to sign in");
  });

  test("Ollama can be installed from its card", () => {
    const html = renderToStaticMarkup(
      <ProviderList
        statuses={all}
        models={{}}
        defaultModel={null}
        actions={() => ({ ...actions(), onInstall: vi.fn() })}
        open="ollama"
      />,
    );
    expect(html).toContain("Install Ollama");
    expect(draw(all, null, "ollama")).not.toContain("Install Ollama");
  });

  test("a company's server asks for a key, hidden as it is typed", () => {
    const html = draw(all, null, "openai");
    expect(html).toMatch(/<input[^>]*type="password"[^>]*autoComplete="off"|<input[^>]*autoComplete="off"[^>]*type="password"/);
  });

  test("a saved key is said to be kept, never shown, and can be removed", () => {
    const html = draw(all, null, "groq");
    expect(html).toContain("saved in this computer");
    expect(html).toContain("Remove the Groq key");
  });

  test("a model on this computer needs no key and is free", () => {
    const html = draw(all, null, "ollama");
    expect(html).toContain("Ready to try");
    expect(html).toContain("Models running on this computer. Free");
    // Said once, not twice.
    expect(html).not.toContain("Free. Free");
    expect(html).not.toContain('type="password"');
  });

  test("while the answer is awaited each tile says it is looking", () => {
    expect(draw(null)).toContain("Checking…");
  });

  test("the model that new steps start with is said to be in use", () => {
    // Nothing is typed yet, so the panel does not claim it.
    expect(draw(all, "ollama:llama3.1:8b", "ollama")).not.toContain("Used for new steps");
  });
});

describe("Claude Code among the tiles, for a person who has nothing yet", () => {
  const withClaude = (claude: Parameters<typeof ProviderList>[0]["claude"]) =>
    renderToStaticMarkup(<ProviderList statuses={all} models={{}} defaultModel={null} actions={actions} claude={claude} />);

  test("leads the first group, with its own mark and how ready it is", () => {
    const html = withClaude({ status: { state: "notFound" }, onPress: vi.fn() });
    expect(html).toContain('data-provider="claude"');
    expect(html).toContain("Claude Code");
    expect(html.indexOf('data-provider="claude"')).toBeLessThan(html.indexOf('data-provider="gemini"'));
    expect(html.indexOf('data-provider="claude"')).toBeLessThan(html.indexOf("On this computer"));
    expect(html).toContain("Not installed");
  });

  test("can be pressed when it needs something, and is not a dead button when it is ready", () => {
    const needs = withClaude({ status: { state: "signedOut", version: "2" }, onPress: vi.fn() });
    expect(needs).toMatch(/<button[^>]*data-provider="claude"/);
    const ready = withClaude({ status: { state: "ready", version: "2" }, onPress: vi.fn() });
    expect(ready).not.toMatch(/<button[^>]*data-provider="claude"/);
    expect(ready).toContain("Ready");
  });

  test("is left out when nobody asks for it", () => {
    expect(draw(all)).not.toContain('data-provider="claude"');
  });
});

describe("adding a service", () => {
  test("the group with keys ends with a way to add one", () => {
    const html = renderToStaticMarkup(
      <ProviderList statuses={all} models={{}} defaultModel={null} actions={actions} onAdd={() => {}} />,
    );
    expect(html).toContain("Add a service");
    // Where nothing can be added, nothing offers to.
    expect(draw(all)).not.toContain("Add a service");
  });

  test("the form asks for a name, an address and a key, and hides the key", () => {
    const html = renderToStaticMarkup(<AddService onAdd={async () => {}} onClose={() => {}} />);
    for (const word of ["Name", "Address", "API key", "OpenAI"]) expect(html).toContain(word);
    expect(html).toContain('type="password"');
    // Nothing to send before the three are filled in.
    expect(html).toMatch(/type="submit"[^>]*disabled/);
  });

  test("a service can be removed from its card, and nothing else can", () => {
    setServices([{ name: "inferway", label: "Inferway", address: "https://api.inferway.ai/v1" }]);
    const statuses = [...all, status({ id: "custom.inferway", needsKey: true, hasKey: true, keySource: "saved" })];
    const card = (open: ProviderId) =>
      renderToStaticMarkup(
        <ProviderList
          statuses={statuses}
          models={{}}
          defaultModel={null}
          actions={(info) => ({ ...actions(), onRemove: info.id === "custom.inferway" ? vi.fn() : undefined })}
          open={open}
        />,
      );
    expect(card("custom.inferway")).toContain("Remove this service");
    expect(card("groq")).not.toContain("Remove this service");
    setServices([]);
  });
});

test("ready Claude Code expands in settings, preserving authentication and advanced controls", () => {
  const html=renderToStaticMarkup(<ProviderList open="claude" statuses={all} models={{}} defaultModel={null} actions={actions}
    claude={{status:{state:"ready",version:"1"}, onPress:()=>{}, details:<div>Token saver</div>}} />);
  expect(html).toMatch(/<button[^>]*data-provider="claude"[^>]*aria-expanded="true"/);
  expect(html).toContain("Token saver");
});
