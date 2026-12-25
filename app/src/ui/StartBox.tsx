// What an empty canvas asks: say what the flow should do, pick its connectors, and a
// model builds it. The box is laid out as the chat's, and works like it.

import { useState, type ReactNode } from "react";
import type { McpServer } from "../flow/types";
import { ConnectorChips } from "./ConnectorChips";
import { Plus, Sparkles } from "./icons";

export function StartBox(props: {
  folder: string;
  /** The button for the working folder, and the one for the model that builds. */
  folderMenu: ReactNode;
  modelMenu: ReactNode;
  /** The connectors an empty flow already has. */
  servers: McpServer[];
  onBuild: (description: string, connectors: McpServer[]) => void;
  /** Opens the list of steps, to start by hand. */
  onAdd: () => void;
  onOpen: () => void;
}) {
  const [description, setDescription] = useState("");
  const [connectors, setConnectors] = useState(props.servers);
  const build = () => description.trim() && props.onBuild(description, connectors);

  return (
    <div className="empty">
      <div className="start-box">
        <h2>Describe your flow</h2>
        <div className="start-ask">
          <div className="agent-strip">{props.folderMenu}</div>
          <div className="agent-box">
            <textarea
              aria-label="What should your flow do?"
              placeholder="Read this week's issues, research the two biggest from different sides, and write me a short report."
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              onKeyDown={(e) => {
                // Shift+Enter is a new line.
                if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
                e.preventDefault();
                build();
              }}
            />
            <div className="agent-foot">
              <ConnectorChips folder={props.folder} chosen={connectors} onChange={setConnectors} />
              {props.modelMenu}
              <button
                type="button"
                className="btn btn-primary btn-small"
                aria-label="Build it with AI"
                title="Build it with AI (Enter)"
                disabled={!description.trim()}
                onClick={build}
              >
                <Sparkles size={15} aria-hidden="true" /> Build
              </button>
            </div>
          </div>
        </div>
        <div className="empty-actions">
          <button type="button" className="btn" onClick={props.onAdd}>
            <Plus size={16} aria-hidden="true" /> Add first step
          </button>
          <button type="button" className="btn btn-quiet" onClick={props.onOpen}>
            Open a flow file
          </button>
        </div>
        <p>A flow file can also be dropped here.</p>
      </div>
    </div>
  );
}
