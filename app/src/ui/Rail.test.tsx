import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { ProviderStatus } from "../api";
import type { ClaudeStatus } from "../flow/claude";
import type { Conversation } from "../flow/talks";
import { Rail } from "./Rail";

const shown = (compact: boolean) =>
  renderToStaticMarkup(
    <Rail
      view="canvas"
      waiting={false}
      claude={null}
      claudeChosen={null}
      compact={compact}
      onToggle={() => {}}
      onView={() => {}} onModels={() => {}}
    />,
  );

describe("the menu at the side", () => {
  test("offers to fold itself while the words show", () => {
    const html = shown(false);
    expect(html).toContain("Fold the menu");
    expect(html).toContain('aria-expanded="true"');
    expect(html).not.toContain("data-compact");
  });

  test("offers to open again while only the pictures show", () => {
    const html = shown(true);
    expect(html).toContain("Open the menu");
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain("data-compact");
  });

  test("still names every place for a screen reader when short", () => {
    const html = shown(true);
    for (const name of ["New chat", "Playground", "Flows", "Skills &amp; tools", "Runs", "Schedules", "Help", "Settings"]) {
      expect(html).toContain(`>${name}</span>`);
    }
  });

  test("starts with a new chat, and keeps Help and Settings at the bottom", () => {
    const html = shown(false);
    const at = ["New chat", "Playground", "Flows", "Skills &amp; tools", "Runs", "Schedules", "Help", "Settings"].map((name) =>
      html.indexOf(`>${name}</span>`),
    );
    expect([...at].sort((a, b) => a - b)).toEqual(at);
  });

  test("says so when something waits for the person, and only then", () => {
    const waiting = renderToStaticMarkup(
      <Rail view="flows" waiting claude={null} claudeChosen={null} compact={false} onToggle={() => {}} onView={() => {}} onModels={() => {}} />,
    );
    expect(waiting).toContain("Waiting for you");
    expect(shown(false)).not.toContain("Waiting for you");
  });

  test("puts the button that folds it by the name, above the places, where it is always seen", () => {
    const html = shown(false);
    const fold = html.indexOf("side-fold");
    expect(fold).toBeGreaterThan(html.indexOf("brand-text"));
    expect(fold).toBeLessThan(html.indexOf("Playground"));
  });
});

describe("the recent chats", () => {
  const chat = (id: string, title: string, folder = "C:\\work\\shop"): Conversation => ({
    id,
    folder,
    title,
    at: Date.now() - 2 * 60 * 1000,
    cost: 0,
    used: 0,
    window: null,
    items: [],
  });
  const withChats = (chats: Conversation[], more: Partial<Parameters<typeof Rail>[0]> = {}) =>
    renderToStaticMarkup(
      <Rail
        view="home"
        waiting={false}
        claude={null}
        claudeChosen={null}
        compact={false}
        onToggle={() => {}}
        onView={() => {}} onModels={() => {}}
        chats={chats}
        onChat={() => {}}
        onRemoveChat={() => {}}
        {...more}
      />,
    );

  test("lists each chat by its title and how long ago, under its folder", () => {
    const html = withChats([chat("a", "Sort my invoices"), chat("b", "Morning mail", "/home/me/mail/")]);
    expect(html).toContain("Recent chats");
    expect(html).toMatch(/>shop<\/h3>.*Sort my invoices/);
    expect(html).toMatch(/>mail<\/h3>.*Morning mail/);
    expect(html).toContain("2 minutes ago");
  });

  test("lists all of them, not only the latest few", () => {
    const many = Array.from({ length: 30 }, (_, at) => chat(String(at), `Chat ${at}`));
    expect(withChats(many).match(/class="side-run"/g)).toHaveLength(30);
  });

  test("can remove each, and marks the one on the screen", () => {
    const html = withChats([chat("a", "First"), chat("b", "Second")], { openChat: "b" });
    expect(html).toContain('aria-label="Remove First"');
    expect(html).toContain('aria-label="Remove Second"');
    expect(html.match(/aria-current="true"/g)).toHaveLength(1);
  });

  test("leaves the one being answered alone", () => {
    const html = withChats([chat("a", "First"), chat("b", "Second")], { openChat: "a", busy: true });
    expect(html).toMatch(/aria-label="Remove First" disabled=""/);
    expect(html).not.toMatch(/aria-label="Remove Second" disabled=""/);
  });

  test("can share the flows of each, the one being answered too", () => {
    const html = withChats([chat("a", "First"), chat("b", "Second")], { openChat: "a", busy: true });
    expect(html).toContain('aria-label="Share the flows of First"');
    expect(html).toContain('aria-label="Share the flows of Second"');
    expect(html).not.toMatch(/aria-label="Share the flows of First" disabled=""/);
  });

  test("leaves the heading out before the first chat", () => {
    expect(withChats([])).not.toContain("Recent chats");
  });
});

describe("the tools at the bottom of the menu", () => {
  const keyed = (id: string): ProviderStatus => ({
    id,
    reach: "server",
    installed: null,
    signedIn: null,
    needsKey: true,
    hasKey: true,
    keySource: "saved",
    address: null,
    defaultAddress: null,
    customAddress: false,
  });
  const withTools = (
    claude: ClaudeStatus | null,
    providers: ProviderStatus[] = [],
    compact = false,
  ) =>
    renderToStaticMarkup(
      <Rail
        view="canvas"
        waiting={false}
        claude={claude}
        claudeChosen={null}
        providers={providers}
        compact={compact}
        onToggle={() => {}}
        onView={() => {}} onModels={() => {}}
      />,
    );
  const ready: ClaudeStatus = { state: "ready", version: "2.1.0" };

  test("shows Claude's logo with a green ring, and no words, when Claude Code works", () => {
    const html = withTools(ready);
    expect(html).toContain('data-provider="claude"');
    expect(html).toContain('data-state="good"');
    expect(html).toContain('data-ok="true"');
    expect(html).not.toContain("side-label\">Claude Code connected");
  });

  test("keeps the words for a screen reader, on the button", () => {
    expect(withTools(ready)).toContain('aria-label="Claude Code connected."');
  });

  test("shows Claude's logo with no ring when Claude Code is not signed in", () => {
    const html = withTools({ state: "signedOut", version: "2.1.0" });
    expect(html).toContain('data-provider="claude"');
    expect(html).toContain('data-state="off"');
    expect(html).not.toContain('data-state="good"');
    expect(html).toContain('data-ok="false"');
    expect(html).toContain("Claude Code is not signed in.");
  });

  test("says it is checking before Claude Code has answered", () => {
    const html = withTools(null);
    expect(html).toContain('data-state="checking"');
    expect(html).toContain("Checking Claude Code…");
  });

  test("puts the logo of every other tool that works next to Claude's", () => {
    const html = withTools(ready, [keyed("openrouter"), keyed("openai")]);
    expect(html).toContain('data-provider="claude"');
    expect(html).toContain('data-provider="openai"');
    expect(html).toContain('data-provider="openrouter"');
    expect(html).toContain("OpenRouter connected.");
  });

  test("shows another model working while Claude Code does not", () => {
    const html = withTools({ state: "notFound" }, [keyed("openrouter")]);
    expect(html).toContain('data-provider="openrouter"');
    expect(html).toContain('data-ok="true"');
    expect(html).toContain('data-state="off"');
    expect(html).not.toContain("Model ready");
  });

  test("leaves out a company with no key", () => {
    const html = withTools(ready, [{ ...keyed("openrouter"), hasKey: false, keySource: null }]);
    expect(html).not.toContain('data-provider="openrouter"');
  });

  test("counts the tools that do not fit", () => {
    const five = ["openai", "anthropic", "openrouter", "deepseek", "groq"].map(keyed);
    const html = withTools(ready, five);
    expect(html).toContain("+3");
    expect(html).not.toContain('data-provider="groq"');
    expect(html).toContain("Groq connected.");
  });

  test("keeps the logos when the menu is short", () => {
    const html = withTools(ready, [keyed("openrouter")], true);
    expect(html).toContain("data-compact");
    expect(html).toContain('data-provider="claude"');
    expect(html).toContain('data-provider="openrouter"');
  });

  test("opens Settings when pressed, as it always did", () => {
    const html = withTools(ready);
    expect(html).toContain('class="side-status"');
  });
});
