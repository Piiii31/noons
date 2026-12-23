import { Menu as Base } from "@base-ui/react/menu";
import type { ReactElement, ReactNode } from "react";
import { Check, ChevronRight } from "../icons";
import { useLayer } from "./layer";

export interface MenuEntry {
  label: string;
  icon?: ReactNode;
  /** The keys that do the same thing, shown beside the name. */
  keys?: string;
  /** Said quietly under the name. */
  hint?: string;
  /** Tells apart two entries with one name. */
  id?: string;
  /** This one of several is chosen now. */
  checked?: boolean;
  disabled?: boolean;
  /** A line that says something and cannot be pressed: read like the rest. */
  head?: boolean;
  run: () => void;
}

/** A line that opens a menu of its own beside it. */
export interface SubMenu {
  name: string;
  entries: (MenuEntry | null)[];
}

interface Props {
  /** The button that opens the menu. */
  trigger: ReactElement;
  /** `null` draws a divider. */
  entries: (MenuEntry | SubMenu | null)[];
  onOpen?: () => void;
}

function MenuLines({ entries }: Pick<Props, "entries">) {
  const layer = useLayer();
  return (
    <>
      {entries.map((entry, at) =>
        entry && "entries" in entry ? (
          <Base.SubmenuRoot key={entry.name}>
            <Base.SubmenuTrigger className="menu-item">
              {entry.name}
              <ChevronRight size={15} className="ml-auto" aria-hidden="true" />
            </Base.SubmenuTrigger>
            <Base.Portal container={layer.container}>
              <Base.Positioner className="layer" positionMethod={layer.positionMethod}>
                <Base.Popup className="menu menu-tall">
                  <MenuLines entries={entry.entries} />
                </Base.Popup>
              </Base.Positioner>
            </Base.Portal>
          </Base.SubmenuRoot>
        ) : entry ? (
          <Base.Item
            key={entry.id ?? entry.label}
            className="menu-item"
            disabled={entry.disabled || entry.head}
            data-head={entry.head || undefined}
            onClick={entry.run}
          >
            <span className="menu-icon">{entry.icon}</span>
            {entry.hint ? (
              <span className="menu-words">
                {entry.label}
                <span className="hint">{entry.hint}</span>
              </span>
            ) : (
              entry.label
            )}
            {entry.keys && <kbd>{entry.keys}</kbd>}
            {entry.checked && <Check size={16} className="menu-check" role="img" aria-label="Chosen" />}
          </Base.Item>
        ) : (
          <Base.Separator key={`line-${at}`} className="menu-line" />
        ),
      )}
    </>
  );
}

export function Menu({ trigger, entries, onOpen }: Props) {
  const layer = useLayer();
  return (
    <Base.Root onOpenChange={(open) => open && onOpen?.()}>
      <Base.Trigger render={trigger} />
      <Base.Portal container={layer.container}>
        <Base.Positioner sideOffset={4} align="start" className="layer" positionMethod={layer.positionMethod}>
          <Base.Popup className="menu">
            <MenuLines entries={entries} />
          </Base.Popup>
        </Base.Positioner>
      </Base.Portal>
    </Base.Root>
  );
}
