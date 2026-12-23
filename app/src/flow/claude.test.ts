import { describe, expect, it } from "vitest";
import { claudeNotice } from "./claude";

describe("what the app says about Claude Code", () => {
  it("is quiet when all is well", () => {
    const notice = claudeNotice({ state: "ready", version: "2.1.300" }, null);
    expect(notice.ok).toBe(true);
    expect(notice.help).toContain("2.1.300");
  });

  it("gives the command that signs you in", () => {
    const notice = claudeNotice({ state: "signedOut", version: "2.1.300" }, null);
    expect(notice.ok).toBe(false);
    expect(notice.help).toContain("claude auth login");
  });

  it("names the file you chose when nothing runs there", () => {
    const notice = claudeNotice({ state: "notFound" }, "D:\\tools\\claude.exe");
    expect(notice.title).toContain("selected location");
    expect(notice.help).toContain("D:\\tools\\claude.exe");
  });

  it("says where to get it when it is nowhere", () => {
    expect(claudeNotice({ state: "notFound" }, null).help).toContain("claude.com/claude-code");
  });

  it("says that Claude Desktop is not Claude Code, since people mix them up", () => {
    expect(claudeNotice({ state: "notFound" }, null).help).toContain("Claude Desktop");
  });

  it("repeats what went wrong as a sentence", () => {
    const notice = claudeNotice({ state: "broken", message: "it did not answer" }, null);
    expect(notice.help).toMatch(/^It did not answer\./);
  });
});
