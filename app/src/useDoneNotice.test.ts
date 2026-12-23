import { beforeEach, expect, it, vi } from "vitest";

const at = vi.hoisted(() => ({ focused: false, card: true }));
const cardShow = vi.hoisted(() => vi.fn(async (_notice: object) => at.card));
const system = vi.hoisted(() => vi.fn());

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ isFocused: async () => at.focused }),
}));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: async () => true,
  requestPermission: async () => "granted",
  sendNotification: system,
}));
vi.mock("./api", () => ({ api: { cardShow } }));

import { iconPlace, tellAway, tellHidden } from "./useDoneNotice";

const notice = { title: "Weekly update finished", text: "It cost $0.12." };

beforeEach(() => {
  Object.assign(at, { focused: false, card: true });
  vi.clearAllMocks();
});

it("shows the card to someone who looked away, and the system's notification where there is no card", async () => {
  await tellAway(true, notice, () => {});
  expect(cardShow).toHaveBeenCalledWith(notice);
  expect(system).not.toHaveBeenCalled();

  at.card = false;
  await tellAway(true, notice, () => {});
  expect(system).toHaveBeenCalledWith({ title: notice.title, body: notice.text });
});

it("says nothing to someone who looks at Noon, or who does not want to be told", async () => {
  await tellAway(false, notice, () => {});
  at.focused = true;
  await tellAway(true, notice, () => {});
  expect(cardShow).not.toHaveBeenCalled();
  expect(system).not.toHaveBeenCalled();
});

it("says where Noon went the first time its window is closed, and only then", async () => {
  const kept = new Map<string, string>();
  vi.stubGlobal("localStorage", { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => kept.set(key, value) });
  tellHidden();
  tellHidden();
  await vi.waitFor(() => expect(cardShow).toHaveBeenCalled());
  expect(cardShow).toHaveBeenCalledTimes(1);
  expect(cardShow).toHaveBeenCalledWith({ title: "Noon is still running", text: expect.stringContaining("quit") });
  vi.unstubAllGlobals();
  expect(iconPlace("Mozilla/5.0 (Windows NT 10.0; Win64; x64)")).toContain("beside the clock");
  expect(iconPlace("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)")).toContain("top of the screen");
  expect(iconPlace("Mozilla/5.0 (X11; Linux x86_64)")).toContain("in the panel");
});
