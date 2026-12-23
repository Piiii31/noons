import { useCallback, useEffect, useMemo, useState } from "react";
import { api, type Example, type Favorite, type SavedFlow } from "../api";
import { ago, money } from "../flow/form";
import { allNodes } from "../flow/graph";
import { onlyMatching } from "../flow/library";
import type { Flow } from "../flow/types";
import { FlowCard } from "../ui/home/FlowCard";
import {
  Copy,
  FilePlusDuo as FilePlus,
  FileTextDuo as FileText,
  FolderDuo,
  FolderOpenDuo as FolderOpen,
  RefreshCw,
  Search,
  StarDuo,
  WorkflowDuo,
  X,
} from "../ui/icons";
import { IconButton } from "../ui/kit/IconButton";
import { PageEmpty, PageHead } from "../ui/kit/Page";
import { showToast } from "../ui/kit/toasts";

interface Props {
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

/** The flows the person saved: what they come back to, like the chats in a chat app. */
export function Flows(props: Props) {
  const [saved, setSaved] = useState<SavedFlow[] | null>(null);
  const [text, setText] = useState("");
  const [examples, setExamples] = useState<Example[]>([]);
  const now = Date.now();

  const refresh = useCallback(() => {
    api.libraryList().then(setSaved, (e) => showToast({ kind: "error", text: String(e) }));
  }, []);
  useEffect(refresh, [refresh, props.saves]);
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
        about="The flows you saved, newest first. Save one in the Playground and it shows up here."
      >
        <IconButton label="Refresh the list" icon={<RefreshCw size={17} aria-hidden="true" />} onClick={refresh} />
        {saved?.length !== 0 && ways}
      </PageHead>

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
