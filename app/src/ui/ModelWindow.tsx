// Choosing a model: one window wherever one is chosen, with a box to search in, the
// starred models first, then each provider's under its name. The keys stay in the box:
// the arrows move through the list and Enter chooses.

import { useContext, useEffect, useId, useState, type KeyboardEvent, type ReactNode } from "react";
import { Dialog } from "./Dialog";
import { Check, Plus, Search, SlidersHorizontal, Star } from "./icons";
import type { PickerOption } from "./kit/Picker";
import { ModelFavorites } from "./providerModels";

/** How many of one group are drawn: a provider's list can hold hundreds. */
const MOST = 40;

export interface ModelSection {
  /** `null` for the choice that stands for Settings, which is no provider's. */
  heading: string | null;
  art?: ReactNode;
  options: PickerOption[];
  /** How many more of the group fit what was typed, and are not drawn. */
  more: number;
}

/**
 * What the window lists. `short` is what it opens on; once something is typed it looks
 * through `every` model, by name, id or provider. Each model is listed once.
 */
export function modelSections(
  short: PickerOption[],
  every: PickerOption[],
  favorites: string[],
  query: string,
): ModelSection[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const pool = words.length ? every : short;
  const seen = new Set<string>();
  const fresh = (option: PickerOption) => {
    const text = `${option.label} ${option.value} ${option.group ?? ""} ${option.io ?? ""}`.toLowerCase();
    if (seen.has(option.value) || !words.every((word) => text.includes(word))) return false;
    seen.add(option.value);
    return true;
  };
  const sections: ModelSection[] = [];
  const add = (heading: string | null, options: PickerOption[], art?: ReactNode) => {
    if (options.length === 0) return;
    sections.push({ heading, art, options: options.slice(0, MOST), more: Math.max(0, options.length - MOST) });
  };

  add(null, pool.filter((option) => option.value === "").filter(fresh));
  const starred = favorites.flatMap((id) => (id ? (every.find((option) => option.value === id) ?? []) : []));
  add("Favorites", starred.filter(fresh));
  for (const group of new Set(pool.map((option) => option.group))) {
    const options = pool.filter((option) => option.group === group && option.value !== "").filter(fresh);
    add(group ?? "Other", options, options[0]?.groupArt);
  }
  return sections;
}

export function ModelWindow(props: {
  /** What the choice is for, as a screen reader says it. */
  title: string;
  value: string;
  short: PickerOption[];
  every: PickerOption[];
  onPick: (id: string) => void;
  onClose: () => void;
  /** The longer search, by price, tools and maker. */
  onSearchAll?: () => void;
  onAddOther?: () => void;
  /** Said above the list, about the other models at work beside the one chosen here. */
  top?: ReactNode;
}) {
  const id = useId();
  const favorites = useContext(ModelFavorites);
  const [query, setQuery] = useState("");
  /** The model the arrows are on, by its id, so that starring one does not move them. */
  const [pointed, setPointed] = useState(props.value);
  const sections = modelSections(props.short, props.every, favorites.list, query);
  const listed = sections.flatMap((section) => section.options);
  const active = listed.some((option) => option.value === pointed) ? pointed : listed[0]?.value;
  const cell = (value: string) => `${id}-${value}`;

  useEffect(() => {
    if (active !== undefined) document.getElementById(cell(active))?.scrollIntoView({ block: "nearest" });
    // The list is drawn anew with each letter typed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, query]);

  const keys = (event: KeyboardEvent) => {
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (step && listed.length) {
      event.preventDefault();
      const at = listed.findIndex((option) => option.value === active);
      setPointed(listed[(at + step + listed.length) % listed.length].value);
    } else if (event.key === "Enter" && active !== undefined) {
      event.preventDefault();
      props.onPick(active);
    }
  };

  return (
    <Dialog title={props.title} onClose={props.onClose} bare>
      <div className="mw nokey">
        <div className="mw-search">
          <Search size={17} aria-hidden="true" />
          <input
            data-autofocus
            role="combobox"
            aria-expanded="true"
            aria-haspopup="grid"
            aria-controls={`${id}-list`}
            aria-activedescendant={active === undefined ? undefined : cell(active)}
            aria-label="Search models"
            placeholder="Search models…"
            spellCheck={false}
            autoComplete="off"
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setPointed("");
            }}
            onKeyDown={keys}
          />
        </div>
        {props.top}
        <div className="mw-list" id={`${id}-list`} role="grid" aria-label="Models">
          {sections.map((section) => (
            <div key={section.heading ?? ""} role="rowgroup" aria-label={section.heading ?? undefined} className="mw-group">
              {section.heading && (
                <div className="mw-heading" aria-hidden="true">
                  {section.heading === "Favorites" ? <Star size={13} /> : section.art}
                  {section.heading}
                </div>
              )}
              {section.options.map((option) => {
                const starred = favorites.list.includes(option.value);
                return (
                  <div
                    key={option.value}
                    role="row"
                    aria-selected={option.value === props.value}
                    className="mw-row"
                    data-active={option.value === active || undefined}
                    onMouseMove={() => setPointed(option.value)}
                  >
                    <div role="gridcell" id={cell(option.value)} className="mw-cell">
                      <button type="button" className="mw-option" onClick={() => props.onPick(option.value)}>
                        {option.art}
                        <span className="mw-words">
                          <span className="mw-name">{option.label}</span>
                          {option.about && <span className="hint">{option.about}</span>}
                          {option.io && <span className="hint mw-io">{option.io}</span>}
                        </span>
                        {option.value === props.value && <Check size={16} aria-hidden="true" />}
                      </button>
                    </div>
                    {option.value !== "" && (
                      <div role="gridcell">
                        <button
                          type="button"
                          className="mw-star"
                          aria-pressed={starred}
                          aria-label={
                            starred ? `Remove ${option.label} from favorites` : `Add ${option.label} to favorites`
                          }
                          title={starred ? "Remove from favorites" : "Add to favorites"}
                          onClick={() => favorites.toggle(option.value)}
                        >
                          <Star size={16} aria-hidden="true" />
                        </button>
                      </div>
                    )}
                  </div>
                );
              })}
              {section.more > 0 && <p className="hint mw-more">{`${section.more} more. Type more of the name.`}</p>}
            </div>
          ))}
          {sections.length === 0 && <p className="mw-empty">No model fits.</p>}
        </div>
        <div className="mw-foot">
          {props.onSearchAll && (
            <button type="button" className="btn btn-small btn-quiet" onClick={props.onSearchAll}>
              <SlidersHorizontal size={14} aria-hidden="true" /> Filter by price and maker…
            </button>
          )}
          {props.onAddOther && (
            <button type="button" className="btn btn-small btn-quiet" onClick={props.onAddOther}>
              <Plus size={14} aria-hidden="true" /> Add other models…
            </button>
          )}
          <span className="hint grow mw-keys">↑↓ move · Enter choose · Esc close</span>
        </div>
      </div>
    </Dialog>
  );
}
