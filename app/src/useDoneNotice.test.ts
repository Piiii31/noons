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

import { tellAway } from "./useDoneNotice";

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
