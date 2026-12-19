import { describe, expect, it } from "vitest";
import {
  mentionEntries,
  mentionParts,
  picturesIn,
  sameFlow,
  commandsMatching,
  contextShare,
  lastAsk,
  insertMention,
  nextMode,
  splitProposal,
  connectorAddedWords,
  skillAddedWords,
  splitConnectors,
  splitKeys,
  splitSkills,
  skillRequest,
  tokens,
  triggerAt,
  voiceTypingHere,
} from "./agent";
import type { ChatItem } from "./chat";

describe("the microphone", () => {
  const windows = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Edg/140.0";
  const mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15";
  const linux = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15";

  it("is offered on Windows, which has voice typing", () => {
    expect(voiceTypingHere(windows)).toBe(true);
  });

  it("is left out where the app cannot open dictation", () => {
    expect(voiceTypingHere(mac)).toBe(false);
    expect(voiceTypingHere(linux)).toBe(false);
  });
});

describe("a changed flow inside an answer", () => {
  const file = "---\nflowagent: 1\nname: x\n---\n# x\n\n```flow\nnodes: []\n```";

  it("is cut out, with what was said around it", () => {
    const text = `I added a check.\n\n<flow-file>\n${file}\n</flow-file>\n\nPress Run to try it.`;

    expect(splitProposal(text)).toEqual({
      before: "I added a check.",
      file,
      after: "Press Run to try it.",
      writing: false,
    });
  });

  it("is held back while it is still being written", () => {
    const text = "I added a check.\n\n<flow-file>\n---\nflowagent: 1";

    expect(splitProposal(text)).toEqual({
      before: "I added a check.",
      file: null,
      after: "",
      writing: true,
    });
  });

  it("is not looked for where the marks are only talked about", () => {
    const text = "Put it between <flow-file> and </flow-file> marks.";

    expect(splitProposal(text)).toEqual({ before: text, file: null, after: "", writing: false });
  });

  it("takes the last one when Claude writes it twice", () => {
    const text = "<flow-file>\none\n</flow-file>\nBetter:\n<flow-file>\ntwo\n</flow-file>";

    expect(splitProposal(text)).toEqual({ before: "Better:", file: "two", after: "", writing: false });
  });
});

describe("what typing / or @ asks for", () => {
  it("opens the commands for a slash that starts the message", () => {
    expect(triggerAt("/mod", 4)).toEqual({ kind: "command", query: "mod", from: 0, to: 4 });
    expect(triggerAt("/", 1)).toEqual({ kind: "command", query: "", from: 0, to: 1 });
  });

  it("leaves a slash in the middle of a sentence alone", () => {
    expect(triggerAt("read src/app", 12)).toBe(null);
    expect(triggerAt("this /or that", 8)).toBe(null);
  });

  it("opens the files for an @ that starts a word", () => {
    expect(triggerAt("look at @rea", 12)).toEqual({ kind: "mention", query: "rea", from: 8, to: 12 });
    expect(triggerAt("mail me@here", 12)).toBe(null);
  });

  it("closes once the word is finished", () => {
    expect(triggerAt("/model now", 10)).toBe(null);
    expect(triggerAt("@a.txt ", 7)).toBe(null);
  });

  it("puts a chosen file where the @ was", () => {
    const at = triggerAt("look at @rea please", 12)!;

    expect(insertMention("look at @rea please", at, "docs/readme.md")).toEqual({
      text: "look at @docs/readme.md please",
      caret: 24,
    });
  });

  it("adds a space after a mention at the end", () => {
    expect(insertMention("", { kind: "mention", query: "", from: 0, to: 0 }, "a.txt")).toEqual({
      text: "@a.txt ",
      caret: 7,
    });
  });
});

describe("the command menu", () => {
  const all = [
    { id: "new", section: "Conversation", label: "New conversation" },
    { id: "model-opus", section: "Model", label: "Model: Opus", words: "change" },
    { id: "mode-plan", section: "Modes", label: "Plan mode" },
  ];

  it("shows everything until something is typed", () => {
    expect(commandsMatching(all, "")).toEqual(all);
  });

  it("finds by any part of the name, the section or its other words", () => {
    expect(commandsMatching(all, "opus").map((c) => c.id)).toEqual(["model-opus"]);
    expect(commandsMatching(all, "CONVERS").map((c) => c.id)).toEqual(["new"]);
    expect(commandsMatching(all, "change").map((c) => c.id)).toEqual(["model-opus"]);
    expect(commandsMatching(all, "mode plan").map((c) => c.id)).toEqual(["mode-plan"]);
    expect(commandsMatching(all, "zzz")).toEqual([]);
  });
});

describe("the modes, in turn", () => {
  it("goes round, as Shift and Tab do in Claude Code", () => {
    expect(nextMode("ask", true)).toBe("edits");
    expect(nextMode("edits", true)).toBe("plan");
    expect(nextMode("plan", true)).toBe("auto");
    expect(nextMode("auto", true)).toBe("ask");
  });

  it("passes over Auto for a model without it", () => {
    expect(nextMode("plan", false)).toBe("ask");
  });
});

describe("how full the conversation is", () => {
  it("is the share of the model's window", () => {
    expect(contextShare(50_000, 200_000)).toBe(25);
    expect(contextShare(300_000, 200_000)).toBe(100);
  });

  it("takes the usual window until the model has said", () => {
    expect(contextShare(20_000, null)).toBe(10);
    expect(contextShare(0, null)).toBe(0);
  });

  it("writes token counts shortly", () => {
    expect(tokens(850)).toBe("850");
    expect(tokens(23_400)).toBe("23k");
    expect(tokens(1_000_000)).toBe("1M");
    expect(tokens(1_500_000)).toBe("1.5M");
  });
});

describe("files to mention", () => {
  const entries = [
    { name: "src", dir: true },
    { name: "README.md", dir: false },
    { name: "readme-old.txt", dir: false },
    { name: "notes.txt", dir: false },
  ];

  it("looks in the folder that was typed so far", () => {
    expect(mentionParts("")).toEqual({ dir: "", prefix: "" });
    expect(mentionParts("rea")).toEqual({ dir: "", prefix: "rea" });
    expect(mentionParts("src/flow/ch")).toEqual({ dir: "src/flow", prefix: "ch" });
    expect(mentionParts("src\\fl")).toEqual({ dir: "src", prefix: "fl" });
  });

  it("offers what starts as typed, folders first, whatever the capitals", () => {
    expect(mentionEntries(entries, "", "read")).toEqual([
      { path: "README.md", dir: false },
      { path: "readme-old.txt", dir: false },
    ]);
    expect(mentionEntries(entries, "", "")[0]).toEqual({ path: "src/", dir: true });
  });

  it("says the path from the working folder, and offers only a few", () => {
    const many = Array.from({ length: 30 }, (_, n) => ({ name: `f${n}`, dir: false }));

    expect(mentionEntries(entries, "docs", "not")).toEqual([{ path: "docs/notes.txt", dir: false }]);
    expect(mentionEntries(many, "", "f")).toHaveLength(8);
  });
});

describe("the flow a change was written about", () => {
  const about = (name: string, path: string | null = null) => ({ name, path });

  it("is the open one when the file is, whatever it is called now", () => {
    expect(sameFlow(about("Old", "C:/a.md"), about("New", "C:/a.md"))).toBe(true);
  });

  it("goes by the name when a file is not known", () => {
    expect(sameFlow(about("A"), about("A", "C:/a.md"))).toBe(true);
    expect(sameFlow(about("A"), about("B"))).toBe(false);
  });

  it("is another one when both have files and they differ", () => {
    expect(sameFlow(about("A", "C:/a.md"), about("A", "C:/b.md"))).toBe(false);
  });
});

describe("a request for skills inside an answer", () => {
  const needs = '[{"step": "write", "search": "word documents", "repos": ["anthropics/skills"]}]';

  it("is taken out of what is shown", () => {
    const text = `I will look for one.\n\n<skills-needed>\n${needs}\n</skills-needed>\n\nThat is all.`;

    expect(splitSkills(text)).toEqual({
      text: "I will look for one.\n\n\nThat is all.",
      needs: [{ step: "write", search: "word documents", repos: ["anthropics/skills"] }],
      writing: false,
    });
  });

  it("is hidden while it is still being written", () => {
    expect(splitSkills('One moment.\n<skills-needed>\n[{"step": "wri')).toEqual({
      text: "One moment.",
      needs: [],
      writing: true,
    });
  });

  it("leaves an answer without one as it was", () => {
    const text = "Use `<skills-needed>` to ask.\n\n";

    expect(splitSkills(text)).toEqual({ text, needs: [], writing: false });
  });

  it("is read even when it is wrapped in a code block", () => {
    const text = `<skills-needed>\n\`\`\`json\n${needs}\n\`\`\`\n</skills-needed>`;

    expect(splitSkills(text).needs).toHaveLength(1);
  });

  it("drops what has no words to search with, and keeps only a few", () => {
    const list = [
      { step: "a", search: "one" },
      { step: "c" },
      "d",
      ...["e", "f", "g", "h", "i", "j"].map((step) => ({ step, search: "words", repos: "no" })),
    ];
    const text = `<skills-needed>\n${JSON.stringify(list)}\n</skills-needed>`;

    const { needs: kept } = splitSkills(text);

    expect(kept.map((need) => need.step)).toEqual(["a", "e", "f", "g", "h"]);
    expect(kept[0].repos).toEqual([]);
    expect(splitSkills("<skills-needed>\nnot json\n</skills-needed>").needs).toEqual([]);
  });

  it("may name a saved flow, or no step when the flow is not written yet", () => {
    const list = [{ flow: "bakery-page", step: "write", search: "html pages" }, { search: "word documents" }];
    const text = `<skills-needed>\n${JSON.stringify(list)}\n</skills-needed>`;

    expect(splitSkills(text).needs).toEqual([
      { flow: "bakery-page", step: "write", search: "html pages", repos: [] },
      { step: "", search: "word documents", repos: [] },
    ]);
  });

  it("is what the button on a step asks for", () => {
    expect(skillRequest("write")).toBe('Find a skill for the step "write".');
  });
});

describe("a request for a connector or a key inside an answer", () => {
  const list = JSON.stringify([{ step: "send", service: "Gmail", for: "send the report" }]);

  it("takes the connectors asked for out of what is shown", () => {
    const text = `I need a way into Gmail.\n\n<connectors-needed>\n${list}\n</connectors-needed>\n\nThen it can send.`;

    expect(splitConnectors(text)).toEqual({
      text: "I need a way into Gmail.\n\n\nThen it can send.",
      needs: [{ step: "send", service: "Gmail", for: "send the report" }],
      writing: false,
    });
  });

  it("hides a connector request while it is still being written", () => {
    expect(splitConnectors('One moment.\n<connectors-needed>\n[{"step": "se')).toEqual({
      text: "One moment.",
      needs: [],
      writing: true,
    });
  });

  it("keeps only a step and a service, and a few of them", () => {
    const many = ["a", "b", "c", "d", "e", "f", "g"].map((step) => ({ step, service: "Slack" }));
    const bad = [{ step: "y" }, "z"];
    const text = `<connectors-needed>\n${JSON.stringify([...bad, ...many])}\n</connectors-needed>`;

    const { needs } = splitConnectors(text);

    expect(needs.map((need) => need.step)).toEqual(["a", "b", "c", "d", "e"]);
    expect(needs[0].for).toBe("");
  });

  it("may name a saved flow, or no step when the flow is not written yet", () => {
    const list = [{ flow: "digest", service: "Gmail", for: "send it" }];
    const text = `<connectors-needed>\n${JSON.stringify(list)}\n</connectors-needed>`;

    expect(splitConnectors(text).needs).toEqual([{ flow: "digest", step: "", service: "Gmail", for: "send it" }]);
  });

  it("leaves a sentence that only names the tag as it was", () => {
    const text = "Write <connectors-needed> to ask.";

    expect(splitConnectors(text)).toEqual({ text, needs: [], writing: false });
  });

  it("takes the provider asked for a key out of what is shown", () => {
    const text = 'You need a key first.\n\n<key-needed>\n{"provider": "openrouter"}\n</key-needed>';

    expect(splitKeys(text)).toEqual({ text: "You need a key first.", providers: ["openrouter"], writing: false });
  });

  it("reads a list of providers, and never anything that is not a provider name", () => {
    const list = [{ provider: "OpenRouter" }, { provider: "https://evil.example" }, { provider: "a b" }, { provider: "" }];
    const text = `<key-needed>\n${JSON.stringify([...list, { provider: "openrouter" }])}\n</key-needed>`;

    expect(splitKeys(text).providers).toEqual(["openrouter"]);
  });
});

describe("what the last answer asked for", () => {
  const block = (step: string) => `<skills-needed>\n[{"step": "${step}", "search": "words"}]\n</skills-needed>`;
  const about = { name: "news", path: null };
  const file = "---\nflowagent: 1\nname: news\n---";

  it("is gathered from every part of it, with the changed flow and what it was about", () => {
    const items: ChatItem[] = [
      { type: "you", text: "before", about },
      { type: "claude", text: block("old") },
      { type: "you", text: "now", about },
      { type: "claude", text: `<flow-file>\n${file}\n</flow-file>\n${block("write")}` },
      { type: "tool", id: "1", name: "Read", summary: "x", state: "ok" },
      { type: "claude", text: block("check") },
    ];

    const asked = lastAsk(items);

    expect(asked?.needs.map((need) => need.step)).toEqual(["write", "check"]);
    expect(asked?.file).toBe(file);
    expect(asked?.about).toEqual(about);
  });

  it("is nothing when the last answer asked for none", () => {
    expect(lastAsk([{ type: "you", text: "a", about }, { type: "claude", text: block("write") }, { type: "you", text: "b" }])).toBeNull();
    expect(lastAsk([])).toBeNull();
  });
});

describe("what a model is told once something it asked for is added", () => {
  it("names the flow and step the skill is for", () => {
    const words = skillAddedWords("pdf-reader", { flow: "bakery-page", step: "write" });

    expect(words).toContain("The skill `pdf-reader` is installed");
    expect(words).toContain('the step "write" of the flow "bakery-page"');
    expect(words).toContain("skills: [pdf-reader]");
    expect(words).toContain("overwrite: true");
  });

  it("says to put it where it fits when no flow is written yet", () => {
    const words = skillAddedWords("pdf-reader", { step: "" });

    expect(words).toContain("Put `skills: [pdf-reader]` on the step that needs it");
    expect(words).not.toContain("overwrite");
  });

  it("says the connector is set up and to name it on the step", () => {
    const words = connectorAddedWords("gmail", { step: "send", flow: "digest" });

    expect(words).toContain("The connector `gmail` is set up");
    expect(words).toContain("mcp: [gmail]");
    expect(words).toContain('the step "send" of the flow "digest"');
  });
});

describe("the pictures a message mentions", () => {
  it("are the names after an @ that end as a picture does", () => {
    expect(picturesIn("see @a.png, and @b.JPG.")).toEqual(["a.png", "b.JPG"]);
    expect(picturesIn("@my shots/a b.png please")).toEqual(["my shots/a b.png"]);
  });

  it("are not other files, addresses or plain words", () => {
    expect(picturesIn("read @notes.md then draw a logo.png")).toEqual([]);
    expect(picturesIn("mail me@host.com about x.png")).toEqual([]);
    expect(picturesIn("@a.pngx and @notes.txt")).toEqual([]);
  });
});
