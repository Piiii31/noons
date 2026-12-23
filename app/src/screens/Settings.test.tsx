import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { DEFAULTS } from "../flow/settings";
import { FINDABLE, SECTIONS, type SectionId } from "../ui/settingsNav";
import { Settings } from "./Settings";

const page = (at?: SectionId) =>
  renderToStaticMarkup(
    <Settings
      settings={DEFAULTS}
      folder="C:/work"
      onChange={() => {}}
      onPickFolder={() => {}}
      claude={null}
      onProviders={() => {}}
      at={at}
    />,
  );

const shown = (html: string) =>
  [...html.matchAll(/<section id="(\w+)" class="set-card"[^>]*>/g)].filter((found) => !found[0].includes("hidden")).map((found) => found[1]);

describe("the Settings page", () => {
  it("shows one section at a time, and opens at the one that was asked for", () => {
    expect(shown(page())).toEqual([SECTIONS[0].id]);
    expect(shown(page("accounts"))).toEqual(["accounts"]);
  });

  it("has every setting its search offers, by the same words and in the same section", () => {
    const html = page();
    for (const { name, section, under } of FINDABLE) {
      const from = html.indexOf(`<section id="${section}"`);
      const next = html.indexOf('class="set-card"', from + 60);
      // Words that end a tag: the page finds a setting by the whole of its text.
      expect(html.slice(from, next === -1 ? undefined : next), `${section}: ${name}`).toContain(`>${under ?? name}</`);
    }
  });
});
