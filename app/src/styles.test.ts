import { describe, expect, it } from "vitest";
import css from "./styles.css?raw";

/** The variables set in the block that starts with `selector`. */
function variables(selector: string): Record<string, string> {
  const start = css.indexOf(`${selector} {`);
  if (start < 0) return {};
  const body = css.slice(start, css.indexOf("\n}", start));
  return Object.fromEntries(
    [...body.matchAll(/(--[\w-]+):\s*([^;]+);/g)].map(([, name, value]) => [name, value.trim()]),
  );
}

const light = variables(":root");
const dark = { ...light, ...variables(':root[data-theme="dark"]') };

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5]
    .map((at) => parseInt(hex.slice(at, at + 2), 16) / 255)
    .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [high, low] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (high + 0.05) / (low + 0.05);
}

/** Every pair of text and what is behind it. */
const TEXT: [string, string][] = [
  ...["--text-primary", "--secondary-ink", "--rose-ink", "--success-ink", "--danger-ink"].flatMap(
    (ink): [string, string][] => [
      [ink, "--surface"],
      [ink, "--surface-muted"],
      [ink, "--background"],
    ],
  ),
  ["--text-primary", "--lime-wash"],
  ["--text-primary", "--rose-wash"],
  ["--text-primary", "--danger-wash"],
  ["--text-primary", "--amber-wash"],
  ["--secondary-ink", "--lime-wash"],
  ["--secondary-ink", "--rose-wash"],
  ["--amber-ink", "--amber-wash"],
  ["--amber-ink", "--surface"],
  ["--danger-ink", "--danger-wash"],
  ["--on-lime", "--brand-lime"],
  ["--sidebar-text", "--sidebar"],
  ["--sidebar-muted", "--sidebar"],
  ["--sidebar-text", "--sidebar-raised"],
  ["--sidebar-muted", "--sidebar-raised"],
];

describe("the colours", () => {
  it("are the ones that were asked for", () => {
    expect(light).toMatchObject({
      "--brand-lime": "#9BEA52",
      "--brand-rose": "#FE3494",
      "--brand-slate": "#373A40",
      "--background": "#F8F7F9",
      "--surface": "#FFFFFF",
      "--surface-muted": "#F8F7F9",
      "--sidebar": "#24262B",
      "--text-primary": "#25262B",
      "--text-secondary": "#777982",
      "--text-muted": "#A4A5AD",
      "--border": "#EAE8ED",
      "--border-strong": "#DCD9E1",
      "--success": "#76C83C",
      "--danger": "#E65B68",
      "--radius-sm": "8px",
      "--radius-md": "8px",
      "--radius-lg": "12px",
      "--radius-xl": "12px",
    });
  });

  for (const [theme, set] of [
    ["light", light],
    ["dark", dark],
  ] as const) {
    it(`can be read as text in the ${theme} theme`, () => {
      const weak = TEXT.flatMap(([ink, paper]) => {
        const [a, b] = [set[ink], set[paper]];
        if (!/^#[0-9a-f]{6}$/i.test(a ?? "") || !/^#[0-9a-f]{6}$/i.test(b ?? "")) {
          return [`${ink} on ${paper}: not set`];
        }
        const ratio = contrast(a, b);
        return ratio >= 4.5 ? [] : [`${ink} on ${paper}: ${ratio.toFixed(2)}`];
      });
      expect(weak).toEqual([]);
    });
  }
});

describe("a box that scrolls", () => {
  it.each(["\n.agent-log {", "\n:is(.tooltip, .menu, .picker-popup, .step-picker) {"])(
    "holds its screen reader words, which would otherwise stretch the whole window: %s",
    (start) => {
      // Text that is only read out is placed absolutely: without this it is placed by the window.
      const at = css.indexOf(start);
      expect(at).toBeGreaterThan(0);
      expect(css.slice(at, css.indexOf("}", at))).toContain("position: relative;");
    },
  );
});

describe("less motion", () => {
  it.each([':root[data-motion="reduced"] *', "@media (prefers-reduced-motion: reduce) {"])(
    "is had from Settings and from the system: %s",
    (start) => {
      const rule = css.slice(css.indexOf(start)).split("\n}")[0];
      expect(rule).toContain("animation: none !important;");
      expect(rule).toContain("transition: none !important;");
    },
  );
});
