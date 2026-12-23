import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { Found } from "../api";
import { nameOf } from "./ConnectorDialog";
import { FoundList, foundFacts, RegistrySearch } from "./RegistrySearch";

const stripe: Found = {
  id: "com.stripe/mcp",
  title: "mcp",
  about: "Take payments and read your balance.",
  publisher: "stripe.com",
  own: true,
  repository: null,
  hosted: true,
  config: { type: "http", url: "https://mcp.stripe.com" },
  keys: [],
  keyHelp: null,
};
const relay: Found = {
  ...stripe,
  id: "ai.smithery/faithk7-gmail-mcp",
  title: "faithk7-gmail-mcp",
  about: "Mail through a relay.",
  publisher: "smithery.ai",
  own: false,
  keys: ["SMITHERY_API_KEY"],
};

describe("looking a connector up in the registry", () => {
  test("offers a box, a button and says what is sent", () => {
    const html = renderToStaticMarkup(<RegistrySearch onPick={() => {}} />);
    expect(html).toContain("Look one up by name");
    expect(html).toContain("Look it up");
    expect(html).toContain("Only the words you typed are");
    // Nothing to look for yet, so the button waits.
    expect(html).toMatch(/<button[^>]*disabled[^>]*>Look it up/);
  });

  test("shows who published each result and how it runs", () => {
    const html = renderToStaticMarkup(<FoundList found={[stripe, relay]} onPick={() => {}} />);
    expect(html).toContain("stripe.com");
    expect(html).toContain("smithery.ai");
    expect(html).toContain("A service on the web · No key needed");
    expect(html).toContain("Needs a key · Published by someone else");
    expect(html).toContain("Look at who published it before you pick.");
  });

  test("says keys in the plural and does not blame the company's own server", () => {
    expect(foundFacts({ ...stripe, hosted: false, keys: ["A", "B"] })).toBe(
      "Runs on this computer · Needs keys",
    );
    expect(foundFacts(stripe)).not.toContain("someone else");
  });

  test("turns a registry title into a name a flow can use", () => {
    expect(nameOf("faithk7-gmail-mcp")).toBe("faithk7-gmail-mcp");
    expect(nameOf("stripe.mcp server")).toBe("stripe-mcp-server");
    expect(nameOf("...")).toBe("connector");
  });
});
