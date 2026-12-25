import { useEffect, useMemo, useState } from "react";
import { api, type RunRecord, type SavedFlow } from "../../api";
import { ago } from "../../flow/form";
import type { Conversation } from "../../flow/talks";
import type { Flow } from "../../flow/types";
import { unfinished, type Unfinished } from "../../flow/unfinished";
import { ChevronRight, Hand, History, MessageSquare, Workflow } from "../icons";
import { MiniFlow } from "./MiniFlow";

const iconOf = (one: Unfinished) =>
  one.kind === "chat" ? MessageSquare : one.kind === "flow" ? Workflow : one.run.status === "paused" ? Hand : History;

/** The file a line is about, when it is about a flow. */
const fileOf = (one: Unfinished) => (one.kind === "flow" ? one.path : one.kind === "run" ? one.run.source : null);

/** The lists as they were the last time. What stands over them would jump if they came in late each time. */
let last: { runs: RunRecord[]; flows: SavedFlow[] } = { runs: [], flows: [] };

/** The few things most worth going back to. Nothing shows until there is something. */
export function Continue(props: {
  chats: Conversation[];
  onRun: (id: string) => void;
  onChat: (chat: Conversation) => void;
  onFlow: (path: string) => void;
  onAll: () => void;
}) {
  const [runs, setRuns] = useState(last.runs);
  const [flows, setFlows] = useState(last.flows);
  const [drawn, setDrawn] = useState<Record<string, Flow>>({});
  useEffect(() => {
    // Home works without these lists; the pages of their own say what went wrong.
    api.historyList().then(setRuns, () => {});
    api.libraryList().then(setFlows, () => {});
  }, []);
  useEffect(() => void (last = { runs, flows }), [runs, flows]);

  const list = useMemo(() => unfinished(runs, props.chats, flows), [runs, props.chats, flows]);
  const files = list.flatMap((one) => fileOf(one) ?? []).join("\n");
  useEffect(() => {
    for (const path of files.split("\n").filter(Boolean))
      api.openFlow(path).then((flow) => setDrawn((now) => ({ ...now, [path]: flow })), () => {});
  }, [files]);

  if (list.length === 0) return null;
  const open = (one: Unfinished) =>
    one.kind === "run" ? props.onRun(one.run.id) : one.kind === "chat" ? props.onChat(one.chat) : props.onFlow(one.path);

  return (
    <section className="continue" aria-labelledby="continue-title">
      <header>
        <h2 id="continue-title">Continue working</h2>
        <button type="button" className="btn btn-quiet btn-small" onClick={props.onAll}>
          View all flows
        </button>
      </header>
      <ul>
        {list.map((one) => {
          const Icon = iconOf(one);
          const flow = drawn[fileOf(one) ?? ""];
          return (
            <li key={one.key}>
              <button type="button" className="continue-row" onClick={() => open(one)}>
                <span className="badge" data-tone={one.kind === "run" ? "rose" : "lime"} aria-hidden="true">
                  <Icon size={18} />
                </span>
                <span className="continue-words">
                  <strong>{one.title}</strong>
                  <span className="hint">
                    {one.state}, {ago(one.at / 1000, Date.now())}
                  </span>
                </span>
                {flow && <MiniFlow flow={flow} />}
                <ChevronRight size={17} aria-hidden="true" />
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
