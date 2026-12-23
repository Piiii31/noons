import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { Sources } from "./Sources";

it("says for each page whether it was read, and never that it is right", () => {
  const known = {
    url: "https://shop.example/",
    asked: null,
    title: "Shop",
    opened: true,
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
  expect(html).toMatch(/Read today at .* with Obscura/);
  expect(html).toContain("Noon did not open it, so it is not checked");
  expect(html.match(/<button/g)).toHaveLength(1);
  expect(html).toContain("not that the page is right");
});
