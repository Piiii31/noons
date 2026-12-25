import { describe, expect, it } from "vitest";
import { languageOf, saysStop, spoken } from "./voice";

describe("talking to Noon", () => {
  it("knows a stop from a task that begins so", () => {
    for (const text of ["Stop.", "stop it", "Arrête !", "Noon, stop", "Stopp", "para"]) expect(saysStop(text), text).toBe(true);
    for (const text of ["Stop the music in Spotify", "Do not stop", "", "Paragraph"]) expect(saysStop(text), text).toBe(false);
  });

  it("reads an answer out as a person would, without its signs and not for ever", () => {
    const answer = "## Done\n\nSee [the page](https://a.b/c) for **two** `files` [2].\n\n```js\nlet x = 1;\n```\n- one\n- two";
    expect(spoken(answer)).toBe("Done. See the page for two files. one. two.");
    const long = spoken("This is a sentence. ".repeat(100));
    expect(long.length).toBeLessThan(700);
    expect(long).toMatch(/The rest is on the screen\.$/);
  });

  it("reads each language with its own voice", () => {
    expect(languageOf("The page is open and it has the list you asked for")).toBe("en");
    expect(languageOf("La page est ouverte et les résultats sont dans le chat")).toBe("fr");
    expect(languageOf("Die Seite ist offen und das Ergebnis steht nicht da")).toBe("de");
    expect(languageOf("42")).toBeNull();
  });
});
