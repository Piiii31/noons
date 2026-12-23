import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { Answer } from "./Answer";

const shown = (text: string) => renderToStaticMarkup(<Answer text={text} />);

describe("an answer written by a model", () => {
  test("is formatted", () => {
    const html = shown("## Ideas\n\n- **one**\n\n| a | b |\n|---|---|\n| 1 | 2 |");
    expect(html).toContain("<h2>Ideas</h2>");
    expect(html).toContain("<strong>one</strong>");
    expect(html).toContain("<table>");
  });

  test("cannot put its own HTML on the page", () => {
    const html = shown('<script>alert(1)</script>\n\nhi <img src=x onerror="alert(1)">');
    expect(html).not.toMatch(/<script|<img|onerror/);
    expect(html).toContain("hi");
  });

  test("loads no pictures", () => {
    const html = shown("![chart](https://example.com/c.png?secret=1)");
    expect(html).not.toContain("<img");
    expect(html).toContain("chart");
    expect(html).toContain("https://example.com/c.png?secret=1");
  });

  test("shows links as words with their site, which cannot be followed", () => {
    const html = shown("[read this](https://example.com/a) and https://example.com/b");
    expect(html).not.toContain("<a ");
    expect(html).not.toContain("href");
    expect(html).toMatch(/title="Copy https:\/\/example.com\/a"[^>]*>read this<span[^>]*> example.com</);
    expect(html).toContain(">https://example.com/b</button>");
  });

  test("shows the true site of a link that names another", () => {
    expect(shown("[bank.com](https://evil.example/login)")).toContain("> evil.example<");
    expect(shown("[here](https://bank.com@evil.example/)")).toContain("> evil.example<");
  });

  test("puts a table in a box that scrolls, and a Copy beside code", () => {
    expect(shown("| a |\n|---|\n| 1 |")).toMatch(/class="answer-table"[^>]*tabindex="0"/);
    expect(shown("```\nnpm test\n```")).toContain("Copy the code");
    expect(shown("`npm test`")).not.toContain("Copy the code");
  });

  test("drops an address that would run something", () => {
    expect(shown("[x](javascript:alert(1))")).not.toContain("javascript:");
  });
});
