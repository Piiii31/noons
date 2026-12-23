import { useEffect, useId, useState } from "react";
import { api, type ModelTested } from "../api";
import {
  contextWords,
  firstProvider,
  makerChoices,
  priceWords,
  ioWords,
  searchModels,
  searchProviders,
  shortName,
  toolsWords,
  type ModelInfo,
  type Search as SearchState,
  type Searchable,
} from "../flow/modelSearch";
import { toolWords } from "../flow/providerState";
import { joinModel, providerInfo, splitModel, type ProviderId } from "../flow/providers";
import { ModelMark } from "./art";
import { MakerArt, ProviderArt } from "./brand";
import { Dialog } from "./Dialog";
import { CircleAlert, CircleCheck, LoaderCircle, Play, Search } from "./icons";
import { Segmented } from "./kit/Segmented";

/** How many models are drawn at once. A longer list is for typing into, not scrolling. */
const MOST_SHOWN = 100;

const PRICES = [
  { value: "any", label: "All" },
  { value: "free", label: "Free" },
  { value: "paid", label: "Paid" },
] as const;

export interface ViewProps {
  providers: Searchable[];
  provider: ProviderId | null;
  /** `null` while the list is on its way. */
  models: ModelInfo[] | null;
  error: string | null;
  search: SearchState;
  /** The id of the model chosen in the list. */
  chosen: string | null;
  /** The model the step has now, when it is of this provider. */
  current?: string;
  tested: ModelTested | string | null;
  testing?: boolean;
  onSearch: (search: SearchState) => void;
  onProvider: (id: ProviderId) => void;
  onChoose: (id: string) => void;
  onTest: () => void;
  onUse: () => void;
  onClose: () => void;
  onRetry?: () => void;
}

function Row(props: {
  model: ModelInfo;
  /** Whose list it is, for the mark of the model's maker. */
  provider: ProviderId | null;
  chosen: boolean;
  current: boolean;
  onChoose: () => void;
}) {
  const { model } = props;
  const tools = toolsWords(model);
  const context = contextWords(model.context);
  const io = props.provider && ioWords(props.provider, model);
  return (
    <li>
      <button type="button" className="finder-row" aria-pressed={props.chosen} onClick={props.onChoose}>
        {props.provider && <ModelMark model={joinModel(props.provider, model.id)} />}
        <span className="min-w-0 grow">
          <strong className="finder-name">{shortName(model)}</strong>
          {shortName(model) !== model.id && <span className="hint block mono finder-id">{model.id}</span>}
          {io && <span className="hint block">{io}</span>}
        </span>
        <span className="finder-badges">
          <span className="finder-badge" data-tone={model.free ? "good" : "plain"}>
            {priceWords(model)}
          </span>
          {tools && (
            <span className="finder-badge" data-tone={tools.tone}>
              {tools.label}
            </span>
          )}
          {context && <span className="finder-badge">{context}</span>}
          {props.current && <span className="finder-badge" data-tone="good">In use</span>}
        </span>
      </button>
    </li>
  );
}

/** The search itself, drawn from what it is given. */
export function ModelFinderView(props: ViewProps) {
  const id = useId();
  const { search, models, provider } = props;
  const where = props.providers.find((one) => one.id === provider);
  const kept = models ? searchModels(models, search) : [];
  const makers = models ? makerChoices(models, 12) : [];
  const total = models?.length ?? 0;
  const chosen = models?.find((one) => one.id === props.chosen) ?? null;
  const result = typeof props.tested === "object" && props.tested ? toolWords(props.tested.tools) : null;
  const canUse = Boolean(chosen && where?.ready);

  return (
    <Dialog
      title="Find a model"
      icon={Search}
      wide
      onClose={props.onClose}
      actions={
        <>
          <button type="button" className="btn" onClick={props.onClose}>
            Cancel
          </button>
          <button type="button" className="btn btn-primary" disabled={!canUse} onClick={props.onUse}>
            Use this model
          </button>
        </>
      }
    >
      <div className="finder">
        <div className="finder-providers" role="group" aria-label="Where to look">
          {props.providers.map((one) => (
            <button
              key={one.id}
              type="button"
              className="chip finder-provider"
              aria-pressed={one.id === provider}
              onClick={() => props.onProvider(one.id)}
            >
              <ProviderArt provider={one.id} />
              {one.label}
              {!one.ready && <span className="hint">needs a key</span>}
            </button>
          ))}
        </div>

        <div className="finder-search">
          <Search size={16} aria-hidden="true" />
          <input
            id={`${id}-search`}
            type="search"
            className="field grow"
            aria-label="Search models by name"
            placeholder="Search by name, such as llama, gemini or coder"
            spellCheck={false}
            autoComplete="off"
            value={search.query}
            onChange={(e) => props.onSearch({ ...search, query: e.target.value })}
          />
        </div>

        <div className="finder-filters">
          <Segmented
            label="Price"
            value={search.price}
            options={PRICES}
            onChange={(price) => props.onSearch({ ...search, price })}
          />
          <label className="check">
            <input
              type="checkbox"
              checked={search.toolsOnly}
              onChange={(e) => props.onSearch({ ...search, toolsOnly: e.target.checked })}
            />
            <span>
              Can use tools
              <span className="hint block">A step needs them to read files or use connectors.</span>
            </span>
          </label>
        </div>

        {makers.length > 0 && (
          <div className="finder-makers" role="group" aria-label="Made by">
            <button
              type="button"
              className="chip"
              aria-pressed={!search.maker}
              onClick={() => props.onSearch({ ...search, maker: null })}
            >
              All makers
            </button>
            {makers.map((one) => (
              <button
                key={one.maker}
                type="button"
                className="chip"
                aria-pressed={search.maker === one.maker}
                onClick={() => props.onSearch({ ...search, maker: search.maker === one.maker ? null : one.maker })}
              >
                <MakerArt maker={one.maker} />
                {one.name}
                <span className="hint">{one.count}</span>
              </button>
            ))}
          </div>
        )}

        {where && !where.browse ? (
          <p className="hint">{`Add your ${where.label} key in Settings, under Other models, to look through its models.`}</p>
        ) : props.error ? (
          <p className="finder-problem" role="alert">
            <CircleAlert size={15} aria-hidden="true" /> {props.error}{" "}
            {props.onRetry && (
              <button type="button" className="btn btn-small" onClick={props.onRetry}>
                Try again
              </button>
            )}
          </p>
        ) : models === null ? (
          <p className="hint" role="status">
            <LoaderCircle size={14} className="turning" aria-hidden="true" /> Looking up the models…
          </p>
        ) : (
          <>
            <p className="hint" role="status" aria-live="polite">
              {kept.length === total ? `${total} models` : `${kept.length} of ${total} models`}
              {kept.length > MOST_SHOWN && `. Showing the first ${MOST_SHOWN}: type more of the name to narrow it down`}
            </p>
            <div className="finder-area">
            {kept.length === 0 ? (
              <p>
                No model fits.{" "}
                <button
                  type="button"
                  className="link"
                  onClick={() => props.onSearch({ query: "", price: "any", toolsOnly: false, maker: null })}
                >
                  Clear the search
                </button>{" "}
                to see them all.
              </p>
            ) : (
              <ul className="finder-list selectable" aria-label="Models">
                {kept.slice(0, MOST_SHOWN).map((model) => (
                  <Row
                    key={model.id}
                    model={model}
                    provider={provider}
                    chosen={model.id === props.chosen}
                    current={model.id === props.current}
                    onChoose={() => props.onChoose(model.id)}
                  />
                ))}
              </ul>
            )}
            </div>
          </>
        )}

        {chosen && where && (
          <div className="finder-chosen">
            <div className="row">
              <strong className="grow selectable">{chosen.name}</strong>
              {providerInfo(where.id).reach === "server" && (
                <button
                  type="button"
                  className="btn btn-small"
                  disabled={!where.ready || props.testing}
                  onClick={props.onTest}
                >
                  {props.testing ? (
                    <LoaderCircle size={14} className="turning" aria-hidden="true" />
                  ) : (
                    <Play size={14} aria-hidden="true" />
                  )}{" "}
                  Test it
                </button>
              )}
            </div>
            {!where.ready && (
              <p className="warn">{`Add your ${where.label} key in Settings, under Other models, to use it.`}</p>
            )}
            <div role="status" aria-live="polite">
              {typeof props.tested === "string" && (
                <p className="provider-result" data-good="false">
                  <CircleAlert size={15} aria-hidden="true" /> {props.tested}
                </p>
              )}
              {result && typeof props.tested === "object" && props.tested && (
                <p className="provider-result" data-good={result.good}>
                  {result.good ? (
                    <CircleCheck size={15} aria-hidden="true" />
                  ) : (
                    <CircleAlert size={15} aria-hidden="true" />
                  )}{" "}
                  <span>
                    {result.text} <span className="hint">({(props.tested.millis / 1000).toFixed(1)} s)</span>
                  </span>
                </p>
              )}
            </div>
          </div>
        )}
      </div>
    </Dialog>
  );
}

const say = (error: unknown) => String(error);

/**
 * Looking for a model across the providers that have a key, by name, free or paid,
 * with tools or not. A model chosen here goes to the step as `provider:model`; the
 * keys stay where they are kept.
 */
export function ModelFinder(props: {
  /** The model the step has now, as written in the flow. */
  current: string | undefined;
  onPick: (model: string) => void;
  onClose: () => void;
}) {
  const [providers, setProviders] = useState<Searchable[] | null>(null);
  const [provider, setProvider] = useState<ProviderId | null>(null);
  const [lists, setLists] = useState<Partial<Record<ProviderId, ModelInfo[]>>>({});
  const [errors, setErrors] = useState<Partial<Record<ProviderId, string>>>({});
  const [search, setSearch] = useState<SearchState>({ query: "", price: "any", toolsOnly: false });
  const [chosen, setChosen] = useState<string | null>(null);
  const [tested, setTested] = useState<ModelTested | string | null>(null);
  const [testing, setTesting] = useState(false);

  const had = splitModel(props.current);

  useEffect(() => {
    let live = true;
    api.providerStatus().then(
      (statuses) => {
        if (!live) return;
        const list = searchProviders(statuses);
        setProviders(list);
        const own = list.find((one) => one.id === had.provider && one.browse);
        setProvider(own ? own.id : firstProvider(list));
      },
      () => live && setProviders([]),
    );
    return () => {
      live = false;
    };
    // The step's model at the time it opened is where the search starts.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const where = providers?.find((one) => one.id === provider);
  const wanted = where?.browse && provider && lists[provider] === undefined && errors[provider] === undefined;
  useEffect(() => {
    if (!wanted || !provider) return;
    let live = true;
    api.providerCatalog(provider).then(
      (found) => live && setLists((all) => ({ ...all, [provider]: found })),
      (error) => live && setErrors((all) => ({ ...all, [provider]: say(error) })),
    );
    return () => {
      live = false;
    };
  }, [wanted, provider]);

  const pick = (id: ProviderId) => {
    setProvider(id);
    setSearch((now) => ({ ...now, maker: null }));
    setChosen(null);
    setTested(null);
  };

  const test = () => {
    if (!provider || !chosen) return;
    setTested(null);
    setTesting(true);
    api
      .providerTest(provider, chosen)
      .then(setTested, (error) => setTested(say(error)))
      .finally(() => setTesting(false));
  };

  return (
    <ModelFinderView
      providers={providers ?? []}
      provider={provider}
      models={provider ? (lists[provider] ?? null) : null}
      error={provider ? (errors[provider] ?? null) : null}
      search={search}
      chosen={chosen}
      current={provider && had.provider === provider ? had.model : undefined}
      tested={tested}
      testing={testing}
      onSearch={setSearch}
      onProvider={pick}
      onChoose={(id) => {
        setChosen(id);
        setTested(null);
      }}
      onTest={test}
      onUse={() => provider && chosen && props.onPick(joinModel(provider, chosen))}
      onClose={props.onClose}
      onRetry={() => {
        if (!provider) return;
        setErrors(({ [provider]: _gone, ...rest }) => rest);
      }}
    />
  );
}
