import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { toolChecks } from "../flow/health";
import type { Flow } from "../flow/types";
import { Skills } from "./Skills";

const page = (programs: Parameters<typeof toolChecks>[0]["programs"] = []) =>
  renderToStaticMarkup(
    <Skills
      folder=""
      onChanged={() => {}}
      readingModel="opus"
      onReadingModel={() => {}}
      flow={{ graph: { nodes: [], edges: [] } } as unknown as Flow}
      checks={toolChecks({ connectors: [], programs, browser: null, desktop: null })}
      onFix={() => {}}
      onCheck={() => {}}
      onPlayground={() => {}}
    />,
  );

describe("the Skills & tools screen", () => {
  it("says which model searches skills for a step, with a way to change it", () => {
    const html = page();
    expect(html).toContain("Skills for your steps are searched with");
    expect(html).toContain('aria-label="Model for searching skills"');
    expect(html).toContain("Opus");
  });

  it("says in a line each what a skill, a program and a connector are", () => {
    const html = page();
    for (const word of ["Skill", "Program", "Connector"]) expect(html).toContain(`<dt>${word}</dt>`);
  });

  it("counts what the open flow still needs, and lists what is ready as installed", () => {
    const html = page([
      { name: "scraper", installed: false, env: [] },
      { name: "sorter", installed: true, env: [] },
    ]);
    expect(html).toMatch(/Needs setup.*?<span class="chip-n">1<\/span>/);
    expect(html).toContain("sorter is installed");
    expect(html).not.toContain("scraper is not installed");
  });
});
