import { createContext, useContext, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import type { Suggestion } from "./useSuggestion";
import { FlowPicture } from "./FlowPicture";
import { modelAndEffort } from "../../flow/models";
import { assignmentWords } from "../../flow/plan";

const Destination = createContext<HTMLDivElement | null>(null);
export const LatestProposal = createContext(false);

/** Keep the composer mounted while the graph appears or changes. */
export function ChatWorkspace({children}: {children: ReactNode}) {
  const [target, setTarget] = useState<HTMLDivElement | null>(null);
  const [flow, setFlow] = useState(false);
  return <div className="proposal-workspace" data-view={flow ? "flow" : "chat"}>
    <div className="proposal-tabs" role="group" aria-label="Workspace">
      <button type="button" className="btn btn-small" aria-pressed={!flow} onClick={() => setFlow(false)}>Chat</button>
      <button type="button" className="btn btn-small" aria-pressed={flow} onClick={() => setFlow(true)}>Flow</button>
    </div>
    <div className="new-chat"><Destination.Provider value={target}>{children}</Destination.Provider></div>
    <div className="proposal-side" ref={setTarget} />
  </div>;
}

export function ProposalPicture({suggestion}: {suggestion: Suggestion}) {
  const target = useContext(Destination);
  const latest = useContext(LatestProposal);
  const flow = suggestion.draft?.flow;
  if (!flow) return null;
  if (!target || !latest) return <FlowPicture flow={flow} />;
  const rows = suggestion.assignments?.review?.assignments ?? [];
  return createPortal(<section aria-label="Proposed flow">
    <header><span className="hint">Flow preview</span><h2>{flow.meta.name}</h2></header>
    <FlowPicture flow={flow} />
    <ol aria-label="Step details">
      {flow.graph.nodes.map(node => {
        const info = rows.filter(item => item.step === node.id);
        const pending = info.some(item => item.pending || item.kind === "setup");
        return <li key={node.id} data-pending={pending || undefined}>
          <details open={pending || undefined}>
            <summary><strong>{node.id}</strong> · {info.find(i => i.kind === "card")?.id ?? node.type}
              {pending && <span> · Review in chat</span>}</summary>
            {"model" in node && node.model && !info.some(i => i.kind === "model") && <p>{modelAndEffort(node.model, node.effort)}</p>}
            {info.filter(item => item.kind !== "card").map(item =>
              <p key={item.kind + item.id}><b>{item.kind}</b> · {assignmentWords(item)}{item.reason && <small> · {item.reason}</small>}</p>)}
            {"prompt" in node && node.prompt && <p>{node.prompt}</p>}
          </details>
        </li>;
      })}
    </ol>
  </section>,target);
}
