import { describe, expect, it } from "vitest";
import { addLine, installFor, KEPT_LINES, installDone } from "./install";

describe("the lines an install prints", () => {
  it("keeps the newest ones and never an empty one", () => {
    let lines: string[] = [];
    for (let n = 0; n < KEPT_LINES + 30; n++) lines = addLine(lines, `line ${n}`);
    expect(lines).toHaveLength(KEPT_LINES);
    expect(lines.at(-1)).toBe(`line ${KEPT_LINES + 29}`);
    expect(addLine(["a"], "   ")).toEqual(["a"]);
  });

  it("cuts a very long line", () => {
    const [line] = addLine([], "x".repeat(5000));
    expect(line.length).toBeLessThan(600);
  });

  it("drops the colour codes a program prints", () => {
    expect(addLine([], "\u001b[32mDone\u001b[0m")).toEqual(["Done"]);
  });
});

describe("which install a provider's card offers", () => {
  it("knows the four that are installed from a card", () => {
    expect(installFor("gemini")).toBe("gemini");
    expect(installFor("codex")).toBe("codex");
    expect(installFor("opencode")).toBe("opencode");
    expect(installFor("ollama")).toBe("ollama");
    expect(installFor("openai")).toBeNull();
    expect(installFor("claude")).toBeNull();
  });
});

describe("what is said when an install is done", () => {
  it("sends Claude Code on to signing in, or says it is ready", () => {
    expect(installDone("claude", { state: "signedOut", version: "2.1.0" }).next).toBe("sign-in");
    expect(installDone("claude", { state: "ready", version: "2.1.0" }).next).toBe("none");
    expect(installDone("claude", { state: "ready", version: "2.1.0" }).text).toMatch(/signed in/);
    expect(installDone("claude", { state: "notFound" }).text).toMatch(/Close Noon/);
    expect(installDone("claude", null).next).toBe("none");
  });

  it("asks Gemini for a key, since Google no longer signs personal accounts in to it", () => {
    const done = installDone("gemini", null);
    expect(done.next).toBe("none");
    expect(done.text).toContain("aistudio.google.com");
    expect(done.text).toContain("GEMINI_API_KEY");
  });

  it("asks for one sign-in in a terminal after Codex or OpenCode", () => {
    for (const kind of ["codex", "opencode"] as const) {
      const done = installDone(kind, null);
      expect(done.next).toBe("terminal");
      expect(done.text).toMatch(/sign in/i);
    }
  });

  it("has nothing more to do after Node.js or Ollama", () => {
    expect(installDone("node", null).next).toBe("none");
    expect(installDone("ollama", null).next).toBe("none");
    expect(installDone("node", null).text).toMatch(/Gemini|Codex|OpenCode/);
    expect(installDone("opencode", null).title).toBe("OpenCode is installed");
  });
});
