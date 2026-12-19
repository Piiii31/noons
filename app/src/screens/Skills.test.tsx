import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Skills } from "./Skills";

describe("the Skills screen", () => {
  it("says which model searches skills for a step, with a way to change it", () => {
    const html = renderToStaticMarkup(
      <Skills folder="" onChanged={() => {}} onAddToken={() => {}} readingModel="opus" onReadingModel={() => {}} />,
    );
    expect(html).toContain("Skills for your steps are searched with");
    expect(html).toContain('aria-label="Model for searching skills"');
    expect(html).toContain("Opus");
  });
});
