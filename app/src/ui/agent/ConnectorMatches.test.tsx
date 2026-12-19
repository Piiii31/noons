import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import type { Found } from "../../api";
import { searchOnce } from "../../flow/connectorSearch";
import { ConnectorDialog } from "../ConnectorDialog";
import { ConnectorMatches } from "./AskCards";

const found = (id: string, title: string): Found => ({
  id,
  title,
  about: "Reads and sends mail.",
  publisher: "example.com",
  own: true,
  repository: null,
  hosted: true,
  config: { type: "http", url: "https://mail.example.com/mcp" },
  keys: [],
  keyHelp: null,
});

describe("what the chat found for a connector", () => {
  const draw = (list: Found[] | string | null) =>
    renderToStaticMarkup(<ConnectorMatches service="Gmail" found={list} onPick={vi.fn()} />);

  it("says it is looking before there is anything to show", () => {
    expect(draw(null)).toContain("Looking for a Gmail connector");
  });

  it("lists the first few, each to be picked, and who published it", () => {
    const html = draw(["One", "Two", "Three", "Four"].map((name) => found(name, name)));
    expect(html).toContain("Three");
    expect(html).not.toContain("Four");
    expect(html).toContain("example.com");
    expect(html).toContain("<button");
  });

  it("says why when the list could not be asked, and when it has none", () => {
    expect(draw("no internet")).toContain("no internet");
    expect(draw([])).toContain("No connector for Gmail");
  });

  it("opens the dialog on the one picked", () => {
    const html = renderToStaticMarkup(
      <ConnectorDialog folder="C:/work" servers={[]} found={found("x", "Mail Box")} onClose={() => {}} />,
    );
    expect(html).toContain('value="Mail-Box"');
  });
});

describe("searching for a service", () => {
  it("asks once for the same words, and again after a failure", async () => {
    const find = vi.fn(async () => [found("a", "A")]);
    await searchOnce("Slack", find);
    await searchOnce(" slack ", find);
    expect(find).toHaveBeenCalledTimes(1);

    const broken = vi.fn(async () => Promise.reject(new Error("offline")));
    await expect(searchOnce("Notion", broken)).rejects.toThrow("offline");
    await searchOnce("Notion", find);
    expect(find).toHaveBeenCalledTimes(2);
  });
});
