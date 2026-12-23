// Choosing a model: one window wherever one is chosen. At the side, whose models to look
// through; beside it the models, with what each costs and how much it reads; at the foot, all
// that is known of the one pointed at. The keys stay in the search box: the arrows move through
// the list, and Enter takes the model at once, as a double click does.

import { useContext, useEffect, useId, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { api, type ModelTested, type ProviderStatus } from "../api";
import {
  contextWords,
  factWords,
  fewModels,
  makerChoices,
  modelLists,
  nameIn,
  NO_SEARCH,
  priceWords,
  searchModels,
  searchProviders,
  shortName,
  type ModelInfo,
  type ModelList,
  type Search as SearchState,
} from "../flow/modelSearch";
import { readiness, toolWords } from "../flow/providerState";
import { joinModel, PROVIDERS, providerInfo, splitModel, type ProviderId } from "../flow/providers";
import { ModelMark } from "./art";
import { MakerArt, ProviderArt } from "./brand";
import { Dialog } from "./Dialog";
import { Check, CircleAlert, CircleCheck, LayoutGrid, LoaderCircle, Monitor, Play, Plus, Search, Sparkles, Star, X } from "./icons";
import { IconButton } from "./kit/IconButton";
import { ModelCatalog, ModelFavorites, OtherModelsLink, ProviderModels, ProviderStatuses } from "./providerModels";

/** Where to look: at one provider, or at several together. */
export type Place = ProviderId | "all" | "favorites" | "computer";

/** How many of a provider's models stand beside those of others, and how many when it is alone. */
const FEW = 6;
const MOST = 100;

const LOCAL = PROVIDERS.filter((info) => info.local).map((info) => info.id);
const FILTERS = [
  ["free", "Free"],
  ["tools", "Uses tools"],
  ["sees", "Sees pictures"],
] as const;

const nameOf = (id: ProviderId) => (id === "claude" ? "Claude Code" : providerInfo(id).label);
const narrows = (search: SearchState) => Boolean(search.query.trim() || search.free || search.tools || search.sees);

export interface ModelRow {
  /** As a flow writes it. Empty for the choice that names no model. */
  id: string;
  provider: ProviderId;
  model: ModelInfo;
}

export interface ModelGroup {
  /** Whose models these are; `null` where they are of several. */
  provider: ProviderId | null;
  rows: ModelRow[];
  /** How many fit, of which `rows` are the first. */
  total: number;
}

/** What the window lists for a place and a search. */
export function modelGroups(
  lists: ModelList[],
  place: Place,
  search: SearchState,
  favorites: string[],
  value: string | undefined,
  found: Record<string, string[]>,
): ModelGroup[] {
  const row = (provider: ProviderId, model: ModelInfo): ModelRow => ({ id: joinModel(provider, model.id), provider, model });
  if (place === "favorites") {
    // In the order they were starred. One that nothing offers any more is left out.
    const rows = favorites.flatMap((id) => {
      const { provider, model } = splitModel(id);
      const one = lists.find((list) => list.provider === provider)?.models.filter((each) => each.id === model) ?? [];
      return searchModels(one, search, nameOf(provider)).map((each) => row(provider, each));
    });
    return rows.length ? [{ provider: null, rows, total: rows.length }] : [];
  }
  return lists
    .filter(({ provider }) => place === "all" || (place === "computer" ? LOCAL.includes(provider) : provider === place))
    .map((list): ModelGroup => {
      const alone = place !== "all";
      const fit = searchModels(list.models, alone ? search : { ...search, maker: null }, nameOf(list.provider));
      const shown = alone ? fit.slice(0, MOST) : narrows(search) ? fit.slice(0, FEW) : fewModels(list, value, found, FEW);
      return { provider: list.provider, rows: shown.map((model) => row(list.provider, model)), total: fit.length };
    })
    .filter((group) => group.rows.length > 0);
}

/** Why a model of this provider cannot be used yet; `null` when it can. */
function missing(provider: ProviderId, status: ProviderStatus | undefined): string | null {
  if (!status || provider === "claude") return null;
  const absent = status.installed === false || (status.needsKey && !status.hasKey);
  return absent ? readiness(providerInfo(provider), status).word : null;
}

function StarButton(props: { name: string; starred: boolean; onToggle: () => void; tabIndex?: number }) {
  return (
    <button
      type="button"
      className="mw-star"
      tabIndex={props.tabIndex}
      aria-pressed={props.starred}
      aria-label={props.starred ? `Remove ${props.name} from favorites` : `Add ${props.name} to favorites`}
      title={props.starred ? "Remove from favorites" : "Add to favorites"}
      onClick={props.onToggle}
      // Two quick presses are not a double click on the model.
      onDoubleClick={(event) => event.stopPropagation()}
    >
      <Star size={16} aria-hidden="true" />
    </button>
  );
}

/** What is known of the model pointed at, and what can be done with it. */
export function ModelFoot(props: {
  row: ModelRow;
  facts: string;
  status: ProviderStatus | undefined;
  starred: boolean;
  tested: ModelTested | string | null;
  testing: boolean;
  onStar: () => void;
  onTest: () => void;
  onUse: () => void;
  onAddOther: (() => void) | null;
}) {
  const { row, tested } = props;
  const lacks = missing(row.provider, props.status);
  const result =
    typeof tested === "string"
      ? { good: false, text: tested }
      : tested && { ...toolWords(tested.tools), time: ` (${(tested.millis / 1000).toFixed(1)} s)` };
  return (
    <div className="mw-foot">
      <div className="mw-facts">
        <p className="mw-chosen">
          <strong>{shortName(row.model)}</strong>
          {row.model.id && row.model.id !== shortName(row.model) && <span className="hint mono">{row.model.id}</span>}
          {row.id !== "" && <StarButton name={shortName(row.model)} starred={props.starred} onToggle={props.onStar} />}
        </p>
        {!result && !lacks && <p className="hint">{props.testing ? "Asking it to use a tool…" : props.facts}</p>}
        <div role="status">
          {result ? (
            <p className="provider-result" data-good={result.good}>
              {result.good ? <CircleCheck size={15} aria-hidden="true" /> : <CircleAlert size={15} aria-hidden="true" />}
              <span>
                {result.text}
                {"time" in result && <span className="hint">{result.time}</span>}
              </span>
            </p>
          ) : (
            lacks && (
              <p className="provider-result" data-good="false">
                <CircleAlert size={15} aria-hidden="true" />
                <span>
                  {`${nameOf(row.provider)}: ${lacks.toLowerCase()}. `}
                  {props.onAddOther && (
                    <button type="button" className="link" onClick={props.onAddOther}>
                      Set it up
                    </button>
                  )}
                </span>
              </p>
            )
          )}
        </div>
      </div>
      {row.id !== "" && providerInfo(row.provider).reach === "server" && (
        <button
          type="button"
          className="btn"
          disabled={Boolean(lacks) || props.testing}
          title="Sends it one short message and looks at how it uses a tool"
          onClick={props.onTest}
        >
          {props.testing ? (
            <LoaderCircle size={15} className="turning" aria-hidden="true" />
          ) : (
            <Play size={15} aria-hidden="true" />
          )}{" "}
          Test
        </button>
      )}
      <button
        type="button"
        className="btn btn-primary"
        disabled={Boolean(lacks)}
        title="Enter or a double click does the same"
        onClick={props.onUse}
      >
        Use
      </button>
    </div>
  );
}

/** Clicking in the lists leaves the keys in the search box, to type and to use the arrows. */
const keepKeys = (event: MouseEvent) => event.preventDefault();

export function ModelWindow(props: {
  /** What the choice is for. */
  title: string;
  value: string | undefined;
  /** What the choice that names no model is called; `null` where a model has to be chosen. */
  unset: string | null;
  /** The model that choice means, where it means one. */
  standsFor?: string;
  onPick: (id: string) => void;
  onClose: () => void;
  /** Said above the list, about the other models at work beside the one chosen here. */
  top?: ReactNode;
}) {
  const id = useId();
  const value = props.value ?? "";
  const found = useContext(ProviderModels);
  const catalogs = useContext(ModelCatalog);
  const statuses = useContext(ProviderStatuses);
  const favorites = useContext(ModelFavorites);
  const addOther = useContext(OtherModelsLink);
  const [place, setPlace] = useState<Place>(value && favorites.list.includes(value) ? "favorites" : "all");
  const [search, setSearch] = useState(NO_SEARCH);
  /** The model the arrows are on, by its id, so that starring one does not move them. */
  const [pointed, setPointed] = useState(value);
  /** Lists asked for here: `null` while one is on its way, words when it did not come. */
  const [fetched, setFetched] = useState<Partial<Record<ProviderId, ModelInfo[] | string | null>>>({});
  const [tested, setTested] = useState<{ id: string; said: ModelTested | string } | null>(null);
  const [testing, setTesting] = useState<string | null>(null);

  const known = { ...catalogs };
  for (const [provider, list] of Object.entries(fetched)) if (Array.isArray(list)) known[provider] = list;
  const now = splitModel(value).provider;
  // The provider in use comes first, so that its models are not below everyone else's.
  const lists = modelLists(value, found, known).sort((a, b) => Number(b.provider === now) - Number(a.provider === now));
  // A word typed among the favorites is looked for everywhere.
  const looking = place === "favorites" && search.query.trim() ? "all" : place;
  const groups = modelGroups(lists, looking, search, favorites.list, value, found);
  if (props.unset !== null && looking === "all" && !narrows(search)) {
    const { provider, model } = splitModel(props.standsFor);
    const stands = lists.find((list) => list.provider === provider)?.models.find((one) => one.id === model);
    const about = props.standsFor ? nameIn(props.standsFor, known) : "Free or cheapest first";
    const blank = { free: false, tools: null, context: null, inputPrice: null, outputPrice: null };
    groups.unshift({ provider: null, rows: [{ id: "", provider, model: { ...blank, ...stands, id: "", name: props.unset, about } }], total: 1 });
  }
  const rows = groups.flatMap((group) => group.rows);
  const active = rows.find((row) => row.id === pointed) ?? rows[0];
  const cell = (row: ModelRow) => `${id}-${row.id}`;
  const statusOf = (provider: ProviderId) => statuses.find((status) => status.id === provider);

  const looks = searchProviders(statuses).filter((one) => one.browse).map((one) => one.id);
  const providers = PROVIDERS.filter(
    (info) => !info.local && (info.id === "claude" || looks.includes(info.id) || lists.some((list) => list.provider === info.id)),
  ).map((info) => info.id);
  const alone = lists.find((list) => list.provider === looking);
  const makers = alone ? makerChoices(alone.models, 10) : [];
  const asked: ProviderId[] = looking === "all" || looking === "favorites" ? [] : looking === "computer" ? LOCAL : [looking];
  const problem = asked.length === 1 ? fetched[asked[0]] : null;

  const look = (provider: ProviderId) => {
    const keep = (list: ModelInfo[] | string | null) => setFetched((all) => ({ ...all, [provider]: list }));
    keep(null);
    api.providerCatalog(provider).then(keep, (error) => keep(String(error)));
  };
  const go = (next: Place) => {
    setPlace(next);
    setSearch((all) => ({ ...all, maker: null }));
    for (const provider of next === "computer" ? LOCAL : looks.filter((one) => one === next)) {
      if (!catalogs[provider]?.length && fetched[provider] === undefined) look(provider);
    }
  };
  const use = (row: ModelRow) => {
    if (!missing(row.provider, statusOf(row.provider))) props.onPick(row.id);
  };
  const test = (row: ModelRow) => {
    const finish = (said: ModelTested | string) => {
      setTested({ id: row.id, said });
      setTesting(null);
    };
    setTested(null);
    setTesting(row.id);
    api.providerTest(row.provider, row.model.id).then(finish, (error) => finish(String(error)));
  };

  useEffect(() => {
    if (active) document.getElementById(cell(active))?.scrollIntoView({ block: "nearest" });
    // The list is drawn anew with each letter typed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active?.id, looking, search]);

  const keys = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing || !active) return;
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (step) setPointed(rows[(rows.indexOf(active) + step + rows.length) % rows.length].id);
    else if (event.key === "Enter") use(active);
    else return;
    event.preventDefault();
  };

  const at = (where: Place, name: string, icon: ReactNode, note?: ReactNode) => (
    <button key={where} type="button" className="mw-place" aria-pressed={looking === where} onClick={() => go(where)}>
      <span className="mw-place-icon">{icon}</span>
      <span className="mw-place-name">{name}</span>
      {note !== undefined && <span className="mw-place-note">{note}</span>}
    </button>
  );

  const nothing = () => {
    if (asked.some((provider) => fetched[provider] === null)) {
      return (
        <>
          <LoaderCircle size={14} className="turning" aria-hidden="true" /> Looking up the models…
        </>
      );
    }
    if (narrows(search) || search.maker) {
      return (
        <>
          No model fits.{" "}
          <button type="button" className="link" onClick={() => setSearch(NO_SEARCH)}>
            Clear the search
          </button>
          {looking !== "all" && (
            <>
              {" or "}
              <button type="button" className="link" onClick={() => go("all")}>
                look through all models
              </button>
            </>
          )}
          .
        </>
      );
    }
    if (looking === "favorites") return "No favorites yet. Press the star beside a model to keep it here.";
    if (looking === "computer") {
      return (
        <>
          No model was found on this computer. Start Ollama or LM Studio, then{" "}
          <button type="button" className="link" onClick={() => LOCAL.forEach(look)}>
            look again
          </button>
          .
        </>
      );
    }
    return problem ? null : "It lists no models.";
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
            aria-activedescendant={active && cell(active)}
            aria-label="Search models"
            placeholder="Search models…"
            spellCheck={false}
            autoComplete="off"
            value={search.query}
            onChange={(event) => {
              setSearch({ ...search, query: event.target.value });
              setPointed("");
            }}
            onKeyDown={keys}
          />
          <span className="hint">{props.title}</span>
          <IconButton label="Close" icon={<X size={17} />} onClick={props.onClose} />
        </div>
        {props.top}
        <div className="mw-body" onMouseDown={keepKeys}>
          <nav className="mw-side" aria-label="Where to look">
            {at("favorites", "Favorites", <Star size={15} />, favorites.list.length || undefined)}
            {at("all", "All models", <LayoutGrid size={15} />)}
            <hr />
            {providers.map((provider) =>
              at(provider, nameOf(provider), <ProviderArt provider={provider} />, missing(provider, statusOf(provider))?.toLowerCase()),
            )}
            {at("computer", "This computer", <Monitor size={15} />)}
            {addOther && (
              <button
                type="button"
                className="mw-place mw-add"
                onClick={() => {
                  props.onClose();
                  addOther();
                }}
              >
                <span className="mw-place-icon">
                  <Plus size={15} />
                </span>
                <span className="mw-place-name">Add another</span>
              </button>
            )}
          </nav>
          <div className="mw-main">
            <div className="mw-filters" role="group" aria-label="Show only">
              {FILTERS.map(([key, label]) => (
                <button
                  key={key}
                  type="button"
                  className="chip"
                  aria-pressed={search[key]}
                  onClick={() => setSearch({ ...search, [key]: !search[key] })}
                >
                  {label}
                </button>
              ))}
            </div>
            {makers.length > 0 && (
              <div className="mw-filters mw-makers" role="group" aria-label="Made by">
                {makers.map(({ maker, name }) => (
                  <button
                    key={maker}
                    type="button"
                    className="chip"
                    aria-pressed={search.maker === maker}
                    onClick={() => setSearch({ ...search, maker: search.maker === maker ? null : maker })}
                  >
                    <MakerArt maker={maker} /> {name}
                  </button>
                ))}
              </div>
            )}
            {typeof problem === "string" && (
              <p className="mw-problem" role="alert">
                <CircleAlert size={15} aria-hidden="true" /> <span>{problem}</span>
                <button type="button" className="btn btn-small" onClick={() => look(asked[0])}>
                  Try again
                </button>
              </p>
            )}
            <div className="mw-list" id={`${id}-list`} role="grid" aria-label="Models">
              {groups.map((group) => (
                <div
                  key={group.provider ?? ""}
                  role="rowgroup"
                  aria-label={group.provider ? nameOf(group.provider) : undefined}
                  className="mw-group"
                >
                  {group.provider && (
                    <div className="mw-heading" aria-hidden="true">
                      <ProviderArt provider={group.provider} />
                      {nameOf(group.provider)}
                      {looking !== "all" && <span className="mw-place-note">{`${group.total} models`}</span>}
                    </div>
                  )}
                  {group.rows.map((row) => {
                    const { model } = row;
                    const size = contextWords(model.context);
                    const words = `${model.about ?? priceWords(model)}${model.tools === false ? ", no tools" : ""}`;
                    return (
                      <div
                        key={row.id}
                        role="row"
                        aria-selected={row === active}
                        className="mw-row"
                        onClick={() => setPointed(row.id)}
                        onDoubleClick={() => use(row)}
                      >
                        <div role="gridcell" id={cell(row)} className="mw-cell">
                          <span className="mw-dot" aria-hidden="true" />
                          {row.id === "" && !props.standsFor ? (
                            <Sparkles size={15} aria-hidden="true" />
                          ) : (
                            <ModelMark model={row.id || props.standsFor} />
                          )}
                          <span className="mw-name" title={model.id}>
                            {shortName(model)}
                          </span>
                        </div>
                        <div role="gridcell" className="mw-about" title={words}>
                          {words}
                        </div>
                        <div role="gridcell" className="mw-size" title={size ? `Reads up to ${size} tokens at once` : undefined}>
                          {size}
                        </div>
                        <div role="gridcell" className="mw-now">
                          {row.id === value && <Check size={16} role="img" aria-label="In use" />}
                        </div>
                        <div role="gridcell">
                          {/* The keys reach the star at the foot, not one in every line. */}
                          {row.id !== "" && (
                            <StarButton
                              name={shortName(model)}
                              tabIndex={-1}
                              starred={favorites.list.includes(row.id)}
                              onToggle={() => favorites.toggle(row.id)}
                            />
                          )}
                        </div>
                      </div>
                    );
                  })}
                  {group.provider && group.total > group.rows.length && (
                    <p className="mw-more">
                      {looking === "all" ? (
                        <button type="button" className="link" onClick={() => go(group.provider!)}>
                          {`All ${group.total} from ${nameOf(group.provider)}`}
                        </button>
                      ) : (
                        <span className="hint">{`The first ${group.rows.length} of ${group.total}. Type more of the name.`}</span>
                      )}
                    </p>
                  )}
                </div>
              ))}
              {rows.length === 0 && <p className="mw-empty">{nothing()}</p>}
            </div>
            <p className="sr-only" role="status">
              {`${groups.reduce((sum, group) => sum + group.total, 0)} models`}
            </p>
          </div>
        </div>
        {!active ? (
          <div className="mw-foot" />
        ) : (
          <ModelFoot
            row={active}
            facts={
              active.id === "" && !props.standsFor
                ? "Noon chooses among your models each time, a free one or the cheapest first."
                : factWords(active.provider, active.model)
            }
            status={statusOf(active.provider)}
            starred={favorites.list.includes(active.id)}
            tested={tested?.id === active.id ? tested.said : null}
            testing={testing === active.id}
            onStar={() => favorites.toggle(active.id)}
            onTest={() => test(active)}
            onUse={() => use(active)}
            onAddOther={
              addOther &&
              (() => {
                props.onClose();
                addOther();
              })
            }
          />
        )}
      </div>
    </Dialog>
  );
}
