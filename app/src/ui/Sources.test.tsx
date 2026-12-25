import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { Checked, Sources } from "./Sources";

it("says which facts of an answer stand in no page", () => {
  const said = (facts: number, pages: number, missing: string[]) => renderToStaticMarkup(<Checked proof={{ facts, pages, missing }} />).replace(/<[^>]+>/g, "");
  expect(said(14, 8, [])).toBe("Checked: 14 of 14 numbers, dates and names stand in the 8 pages Noon read.");
  expect(said(3, 1, ["203 €", "Jane Smith"])).toBe(
    "Checked: 1 of 3 numbers, dates and names stand in the page Noon read. Not there: 203 €, Jane Smith. They may be worked out, translated or from memory.",
  );
  expect(said(20, 2, Array(11).fill("7.5"))).toContain("7.5 and 3 more.");
});

it("says for each page whether it was read, and never that it is right", () => {
  const known = {
    url: "https://shop.example/",
    asked: null,
    title: "Shop",
    opened: true,
    number: 3,
    at: new Date().toISOString(),
    by: "Obscura",
    folder: "D:/data",
    copy: "page_1.txt",
    picture: null,
  };
  const html = renderToStaticMarkup(
    <Sources
      rows={[
        { url: "https://shop.example/", state: "opened", known },
        { url: "https://made.example/up", state: "unopened" },
      ]}
    />,
  );
  expect(html).toContain("1 opened, 1 not opened");
  expect(html).toContain("[3] Shop");
  expect(html).toMatch(/Read today at .* with Obscura/);
  expect(html).toContain("Noon did not open it, so it is not checked");
  expect(html.match(/<button/g)).toHaveLength(1);
  expect(html).toContain("not that the page is right");
});
