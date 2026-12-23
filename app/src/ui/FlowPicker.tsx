import { useEffect, useState } from "react";
import { api, type Example, type Favorite } from "../api";
import type { Flow } from "../flow/types";
import { Dialog, Section } from "./Dialog";
import { FileText, FolderOpen, Star, Workflow } from "./icons";
import { Cards, type Card } from "./Palette";

/**
 * Chooses a flow to put into the open one as one step. Whatever is chosen is read,
 * like any flow from outside, before it goes in.
 */
export function FlowPicker(props: {
  favorites: Favorite[];
  onFavorite: (id: string) => void;
  onFlow: (flow: Flow) => void;
  onFile: () => void;
  onClose: () => void;
}) {
  const [examples, setExamples] = useState<Example[]>([]);
  useEffect(() => {
    api.examples().then(setExamples, () => setExamples([]));
  }, []);

  const mine: Card[] = props.favorites.map((favorite) => ({
    key: favorite.id,
    name: favorite.name,
    about: favorite.description || `${favorite.steps} ${favorite.steps === 1 ? "step" : "steps"}`,
    icon: Star,
    tone: "amber",
    pick: () => props.onFavorite(favorite.id),
  }));
  const ready: Card[] = examples.map(({ id, flow }) => ({
    key: id,
    name: flow.meta.name,
    about: flow.meta.description,
    icon: FileText,
    tone: "lime",
    pick: () => props.onFlow(flow),
  }));

  return (
    <Dialog
      title="Add a flow as one step"
      icon={Workflow}
      about="Its steps go inside one card, which you connect like any step. Double-click the card to see or change them."
      onClose={props.onClose}
      actions={
        <>
          <button type="button" className="btn mr-auto" onClick={props.onFile}>
            <FolderOpen size={16} aria-hidden="true" /> From a file…
          </button>
          <button type="button" className="btn" onClick={props.onClose}>
            Cancel
          </button>
        </>
      }
    >
      <Section title="Your favorites">
        {mine.length > 0 ? <Cards cards={mine} /> : <p className="hint">Star a flow to keep it here.</p>}
      </Section>
      <Section title="Ready-made">
        <Cards cards={ready} />
      </Section>
    </Dialog>
  );
}
