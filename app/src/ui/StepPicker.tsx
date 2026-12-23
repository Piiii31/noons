import { Popover } from "@base-ui/react/popover";
import { useMemo, useRef, useState } from "react";
import type { Point } from "../canvas/view";
import type { Preset } from "../flow/presets";
import type { NodeType } from "../flow/types";
import { Search } from "./icons";
import { Cards, sought, stepGroups, type Card, type StepGroupId } from "./Palette";

/** "What happens next?", opened where the person pressed or let go of a line. */
export function StepPicker(props: {
  /** Where on the screen. */
  at: Point;
  title: string;
  onPreset: (preset: Preset) => void;
  onAdd: (type: NodeType) => void;
  onAddFlow: () => void;
  /** Step cards that came with a flow or were made, by group. */
  extra?: Partial<Record<StepGroupId, Card[]>>;
  onClose: () => void;
}) {
  const [wanted, setWanted] = useState("");
  const search = useRef<HTMLInputElement>(null);
  /** Where the keyboard goes back to. */
  const came = useRef(document.activeElement as HTMLElement | null);
  const anchor = useMemo(
    () => ({
      getBoundingClientRect: () => DOMRect.fromRect({ x: props.at.x, y: props.at.y, width: 0, height: 0 }),
    }),
    [props.at],
  );

  const groups = stepGroups(props.onPreset, props.onAdd, props.onAddFlow, props.extra);
  const typed = wanted.trim().toLowerCase();
  const found = sought(groups.flatMap((group) => group.cards), typed);

  return (
    <Popover.Root open onOpenChange={(open) => !open && props.onClose()}>
      <Popover.Portal>
        <Popover.Positioner anchor={anchor} side="right" align="start" sideOffset={8} collisionPadding={8} className="layer">
          {/* `nokey`: Delete pressed in here must not take a step off the canvas. */}
          <Popover.Popup className="step-picker nokey" initialFocus={search} finalFocus={came}>
            <Popover.Title className="side-title">{props.title}</Popover.Title>
            <div className="search">
              <Search size={16} aria-hidden="true" />
              <input
                ref={search}
                type="search"
                aria-label="Search steps to add"
                placeholder="Search for a step…"
                value={wanted}
                onChange={(e) => setWanted(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key !== "Enter") return;
                  // Or the same press would also press the button the keyboard goes back to.
                  e.preventDefault();
                  found[0]?.pick();
                }}
              />
            </div>
            {typed ? (
              <div className="mt-2">
                <Cards cards={found} />
                {found.length === 0 && <p className="hint">Nothing here is called that.</p>}
              </div>
            ) : (
              groups.map((group) => (
                <section key={group.id} className="step-group" data-open>
                  <h3 className="side-sub">{group.title}</h3>
                  <Cards cards={group.cards} dense />
                </section>
              ))
            )}
            <p className="hint mt-2">
              Missing a kind of step? Ask for it in the chat: the AI can make a card of its own, and the card travels with
              the flow.
            </p>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
