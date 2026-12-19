// What the first screen does not need is loaded when it is first wanted, and warmed up
// once the first screen is showing, so the window opens fast and moving on is quick.

import { lazy, type ComponentType } from "react";

/** A named export of a module, loaded on demand. */
function named<M extends Record<string, unknown>, K extends keyof M>(
  load: () => Promise<M>,
  key: K,
) {
  return lazy(() =>
    load().then((module) => ({ default: module[key] as ComponentType<Record<string, unknown>> })),
  ) as unknown as M[K];
}

export const Skills = named(() => import("./screens/Skills"), "Skills");
export const History = named(() => import("./screens/History"), "History");
export const Flows = named(() => import("./screens/Flows"), "Flows");
export const Schedules = named(() => import("./screens/Schedules"), "Schedules");
export const Settings = named(() => import("./screens/Settings"), "Settings");

export const CanvasProvider = named(() => import("./canvas/Provider"), "CanvasProvider");
export const Toolbar = named(() => import("./canvas/Toolbar"), "Toolbar");
export const Canvas = named(() => import("./canvas/Canvas"), "Canvas");
export const NodeSettings = named(() => import("./ui/NodeSettings"), "NodeSettings");
export const FlowSettings = named(() => import("./ui/FlowSettings"), "FlowSettings");
export const RunPanel = named(() => import("./ui/RunPanel"), "RunPanel");
export const AgentPanel = named(() => import("./ui/agent/AgentPanel"), "AgentPanel");

export const CreateDialog = named(() => import("./ui/CreateDialog"), "CreateDialog");
export const FlowPicker = named(() => import("./ui/FlowPicker"), "FlowPicker");
export const CallDialog = named(() => import("./ui/CallDialog"), "CallDialog");
export const Help = named(() => import("./screens/Help"), "Help");
export const ImportDialog = named(() => import("./ui/ImportDialog"), "ImportDialog");
export const N8nDialog = named(() => import("./ui/N8nDialog"), "N8nDialog");
export const RunDialog = named(() => import("./ui/RunDialog"), "RunDialog");
export const ScheduleDialog = named(() => import("./ui/RunDialog"), "ScheduleDialog");
export const AllowDialog = named(() => import("./ui/AllowDialog"), "AllowDialog");
export const LimitDialog = named(() => import("./ui/LimitDialog"), "LimitDialog");
export const ConnectDialog = named(() => import("./ui/ConnectDialog"), "ConnectDialog");
export const InstallDialog = named(() => import("./ui/InstallDialog"), "InstallDialog");
export const PublishDialog = named(() => import("./ui/PublishDialog"), "PublishDialog");
export const PackDialog = named(() => import("./ui/PackDialog"), "PackDialog");
export const ShareChat = named(() => import("./ui/ShareChat"), "ShareChat");

/** Fetches the parts of the app that come next, while nobody is waiting for them. */
export function warmUp() {
  const idle = window.requestIdleCallback ?? ((run: () => void) => setTimeout(run, 400));
  idle(() => {
    void import("./canvas/Provider");
    void import("./canvas/Toolbar");
    void import("./canvas/Canvas");
    void import("./ui/NodeSettings");
    void import("./ui/FlowSettings");
    void import("./ui/RunPanel");
    void import("./ui/agent/AgentPanel");
  });
}
