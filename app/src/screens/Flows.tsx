import { useCallback, useEffect, useMemo, useState } from "react";
import { api, type Draft, type Example, type Favorite, type SavedFlow } from "../api";
import { ago, money } from "../flow/form";
import { allNodes } from "../flow/graph";
import { onlyMatching } from "../flow/library";
import type { Flow } from "../flow/types";
import { FlowCard } from "../ui/home/FlowCard";
import {
  Copy,
  FilePen,
  FilePlusDuo as FilePlus,
  FileTextDuo as FileText,
  FolderDuo,
  FolderOpenDuo as FolderOpen,
  RefreshCw,
  Search,
  StarDuo,
  Trash2,
  WorkflowDuo,
  X,
} from "../ui/icons";
import { IconButton } from "../ui/kit/IconButton";
import { PageEmpty, PageHead } from "../ui/kit/Page";
import { showToast } from "../ui/kit/toasts";

interface Props {
  /** The flows that are not saved yet. */
  drafts: Draft[];
  /** Asked for when the page opens, to look for them again. */
  onDrafts: () => void;
  onOpenDraft: (draft: Draft) => void;
  onSaveDraft: (draft: Draft) => void;
  onDeleteDraft: (draft: Draft) => void;
  /** Opens a saved flow, after the usual look at what it does. */
  onOpen: (path: string) => void;
  /** Opens a copy of a saved flow, which is not saved until the person saves it. */
  onDuplicate: (path: string) => void;
  favorites: Favorite[];
  onFavorite: (id: string) => void;
  onRemoveFavorite: (favorite: Favorite) => void;
  onNew: () => void;
  onOpenFile: () => void;
  /** Opens a ready-made flow. */
  onExample: (flow: Flow) => void;
  /** Changes when a flow is saved, so the list reads again. */
  saves: number;
}

const count = (n: number, thing: string) => `${n} ${thing}${n === 1 ? "" : "s"}`;

/** The folder a file is in, by its name, so two flows with one name can be told apart. */
const folderOf = (path: string) => path.split(/[\\/]/).filter(Boolean).slice(-2, -1)[0] ?? "";

/** So many unsaved flows are shown before the person asks for the rest. */
const FEW = 6;

/** The flows Noon keeps by itself because they are in no file yet, or changed since. */
export function Unsaved(props: {
  drafts: Draft[];
  now: number;
  onOpen: (draft: Draft) => void;
  onSave: (draft: Draft) => void;
  onDelete: (draft: Draft) => void;
}) {
  const [all, setAll] = useState(false);
  const { drafts } = props;
  if (!drafts.length) return null;
  return (
    <section aria-labelledby="flows-unsaved" className="mb-5">
      <h2 id="flows-unsaved">Not saved yet</h2>
      <p className="hint">Noon keeps these for you. Press Save to give one a file, or delete it.</p>
      <ul className="flow-grid">
        {(all ? drafts : drafts.slice(0, FEW)).map((draft) => (
          <FlowCard
            key={draft.id}
            name={draft.name}
            about={draft.path ? `Changes to ${draft.path.split(/[\\/]/).pop()}` : draft.description || "No description."}
            meta={`${count(draft.steps, "step")} · changed ${ago(draft.saved, props.now)}`}
            icon={FilePen}
            tone="amber"
            onOpen={() => props.onOpen(draft)}
            extra={
              <>
                <button type="button" className="btn btn-small" aria-label={`Save ${draft.name}`} onClick={() => props.onSave(draft)}>
                  Save
                </button>
                <IconButton
                  label={`Delete ${draft.name}`}
                  icon={<Trash2 size={15} aria-hidden="true" />}
                  onClick={() => props.onDelete(draft)}
                />
              </>
            }
          />
        ))}
      </ul>
      {!all && drafts.length > FEW && (
        <button type="button" className="link mt-3" onClick={() => setAll(true)}>
          Show all {drafts.length}
        </button>
      )}
    </section>
  );
}

/** The flows the person saved: what they come back to, like the chats in a chat app. */
export function Flows(props: Props) {
  const [saved, setSaved] = useState<SavedFlow[] | null>(null);
  const [text, setText] = useState("");
  const [examples, setExamples] = useState<Example[]>([]);
  const now = Date.now();

  const refresh = useCallback(() => {
    api.libraryList().then(setSaved, (e) => showToast({ kind: "error", text: String(e) }));
  }, []);
  // Saving one that was not saved yet adds it here.
  useEffect(refresh, [refresh, props.saves, props.drafts]);
  useEffect(() => void props.onDrafts(), [props.onDrafts]);
  useEffect(() => {
    api.examples().then(setExamples, () => setExamples([]));
  }, []);

  const forget = (flow: SavedFlow) => {
    api.libraryForget(flow.path).then(
      () => {
        showToast({ kind: "info", text: `${flow.name} is off this list. The file is still where you saved it.` });
        refresh();
      },
      (e) => showToast({ kind: "error", text: String(e) }),
    );
  };

  const shown = useMemo(() => onlyMatching(saved ?? [], text), [saved, text]);
  const ways = (
    <>
      <button type="button" className="btn" onClick={props.onOpenFile}>
        <FolderOpen size={16} aria-hidden="true" /> Open a file
      </button>
      <button type="button" className="btn btn-primary" onClick={props.onNew}>
        <FilePlus size={16} aria-hidden="true" /> New flow
      </button>
    </>
  );

  return (
    <main className="screen">
      <PageHead
        title="Flows"
        count={saved?.length ? `${saved.length} saved` : undefined}
        about="Your flows, newest first. Those you did not save are kept too, until you save or delete them."
      >
        <IconButton label="Refresh the list" icon={<RefreshCw size={17} aria-hidden="true" />} onClick={refresh} />
        {saved?.length !== 0 && ways}
      </PageHead>

      <Unsaved
        drafts={props.drafts}
        now={now}
        onOpen={props.onOpenDraft}
        onSave={props.onSaveDraft}
        onDelete={props.onDeleteDraft}
      />

      {saved?.length === 0 ? (
        <PageEmpty
          icon={FolderDuo}
          tone="lime"
          title="No flows saved yet"
          about="Build one in the Playground and press Save. Every flow you save, or open from a file, is listed here."
        >
          {ways}
        </PageEmpty>
      ) : (
        saved && (
          <>
            <label className="search runs-search">
              <Search size={16} aria-hidden="true" />
              <input
                type="search"
                aria-label="Search your flows"
                placeholder="Search by name or what it does"
                value={text}
                onChange={(event) => setText(event.target.value)}
              />
            </label>
            <ul className="flow-grid mt-3" aria-label="Saved flows">
              {shown.map((flow) => (
                <FlowCard
                  key={flow.path}
                  name={flow.name}
                  about={flow.missing ? "This file was moved or deleted." : flow.description || "No description."}
                  meta={
                    flow.missing
                      ? flow.path
                      : [count(flow.steps, "step"), `saved ${ago(flow.saved, now)}`, folderOf(flow.path), ...(flow.offline ? ["works offline"] : [])]
                          .filter(Boolean)
                          .join(" · ")
                  }
                  icon={WorkflowDuo}
                  tone={flow.missing ? "amber" : "lime"}
                  onOpen={() => props.onOpen(flow.path)}
                  extra={
                    <>
                      {!flow.missing && (
                        <IconButton
                          label={`Duplicate ${flow.name}`}
                          icon={<Copy size={15} aria-hidden="true" />}
                          onClick={() => props.onDuplicate(flow.path)}
                        />
                      )}
                      <IconButton
                        label={`Take ${flow.name} off this list. The file stays.`}
                        icon={<X size={15} aria-hidden="true" />}
                        onClick={() => forget(flow)}
                      />
                    </>
                  }
                />
              ))}
            </ul>
            {shown.length === 0 && (
              <p className="hint mt-3">
                No flow matches.{" "}
                <button type="button" className="link" onClick={() => setText("")}>
                  Show them all
                </button>
              </p>
            )}
          </>
        )
      )}

      {props.favorites.length > 0 && (
        <section aria-labelledby="flows-favorites" className="mt-5">
          <h2 id="flows-favorites">Favorites</h2>
          <ul className="flow-grid">
            {props.favorites.map((favorite) => (
              <FlowCard
                key={favorite.id}
                name={favorite.name}
                about={favorite.description || "No description."}
                meta={count(favorite.steps, "step")}
                icon={StarDuo}
                tone="amber"
                onOpen={() => props.onFavorite(favorite.id)}
                extra={
                  <IconButton
                    label={`Take ${favorite.name} out of your favorites`}
                    icon={<X size={15} aria-hidden="true" />}
                    onClick={() => props.onRemoveFavorite(favorite)}
                  />
                }
              />
            ))}
          </ul>
        </section>
      )}

      {examples.length > 0 && (
        <section id="flows-templates" aria-labelledby="flows-templates-title" className="mt-5">
          <h2 id="flows-templates-title">Templates</h2>
          <ul className="flow-grid">
            {examples.map(({ id, flow }) => (
              <FlowCard
                key={id}
                name={flow.meta.name}
                about={flow.meta.description}
                meta={[
                  count(allNodes(flow.graph).length, "step"),
                  flow.meta.budget_usd != null ? `${money(flow.meta.budget_usd)} at most` : "",
                ]
                  .filter(Boolean)
                  .join(", ")}
                icon={FileText}
                tone="lime"
                onOpen={() => props.onExample(flow)}
              />
            ))}
          </ul>
        </section>
      )}
    </main>
  );
}
