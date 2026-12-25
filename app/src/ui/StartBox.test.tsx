import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { StartBox } from "./StartBox";

const box = renderToStaticMarkup(
  <StartBox
    folder="C:/work"
    folderMenu={<button type="button">the folder</button>}
    modelMenu={<button type="button">the model</button>}
    servers={[{ name: "github", config: { command: "npx" } }]}
    onBuild={() => {}}
    onAdd={() => {}}
    onOpen={() => {}}
  />,
);

describe("the box on an empty canvas", () => {
  it("is laid out as the chat's: the folder over it, and the model in it beside what builds", () => {
    const at = ["the folder", "<textarea", "github", "the model", "Build it with AI", "Add first step", "Open a flow file"].map(
      (words) => box.indexOf(words),
    );
    expect(at.every((place) => place >= 0)).toBe(true);
    expect([...at].sort((a, b) => a - b)).toEqual(at);
  });

  it("builds only once something is written", () => {
    expect(box).toMatch(/aria-label="Build it with AI"[^>]*disabled/);
  });
});
