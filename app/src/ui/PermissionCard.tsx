import { Questions } from "./Questions";
import { Assignments } from "./draft/Assignments";
import { useState, type ReactNode } from "react";
import type { Ask } from "../flow/actions";
import { ANSWERS, asksPerson, askWords, flowTool } from "../flow/chat";
import { draftWords, flowFileIn, followUpWords, hasWork, workSummary, type Draft, type Noun } from "../flow/draft";
import { Answer } from "./Answer";
import { Changes, useReplaced } from "./draft/Changes";
import { Suggested } from "./draft/Suggested";
import { useSuggestion, type Source, type Suggestion } from "./draft/useSuggestion";
import { showToast } from "./kit/toasts";
import type { Flow } from "../flow/types";

const EDITS = ["Write", "Edit", "NotebookEdit"];
const COMMANDS = ["Bash", "PowerShell"];

/** What goes into a box on a website or in an app, and what that text is called. */
const INTO: Record<string, [does: string, label: string]> = {
  type: ["Type in", "What it types"],
  add: ["Add to", "What it adds"],
  choose: ["Choose in", "What it chooses"],
};

const words = (value: unknown) => (typeof value === "string" ? value : "");
const piecesOf = (ask: Ask) =>
  Array.isArray(ask.input.pieces) ? (ask.input.pieces as Record<string, unknown>[]) : [];

/** The flow a plan carries, and the words around it. */
const plannedFlow = (ask: Ask) => (ask.tool === "ExitPlanMode" ? flowFileIn(words(ask.input.plan)) : null);

/** The flow a question is about, when it is about one that can be drawn. */
function sourceOf(ask: Ask): Source {
  const planned = plannedFlow(ask);
  if (planned) return { file: planned.file };
  const flow = flowTool(ask.tool);
  if (flow === "write_flow") return { file: words(ask.input.markdown) };
  if (flow === "propose_mission" && piecesOf(ask).length > 0) return { mission: ask.input };
  return null;
}

/** What a drawn suggestion needs to be drawn and changed. */
interface Drawn {
  suggestion: Suggestion;
  who: string;
  onSend?: (draft: Draft) => Promise<boolean>;
  picture: boolean;
}

/** A mission as it is proposed: what will be made, and the pieces it is cut into. */
function Plan({ ask, drawn }: { ask: Ask; drawn: Drawn }) {
  const pieces = piecesOf(ask);
  const reuse = words(ask.input.reuse) && (
    <p>
      Takes over <strong>{words(ask.input.reuse)}</strong>, built before on this computer.
    </p>
  );
  if (pieces.length > 0) {
    return (
      <div className="ask-mission">
        {reuse}
        <Suggested
          {...drawn}
          noun="piece"
          wordsLabel="Read the pieces"
          words={
            <ol className="ask-text" tabIndex={0} aria-label="Its pieces">
              {pieces.map((piece) => {
                const after = Array.isArray(piece.after) ? piece.after.join(", ") : "";
                return (
                  <li key={words(piece.id)}>
                    {words(piece.title) || words(piece.id)}
                    {after && <span className="hint"> after {after}</span>}
                  </li>
                );
              })}
            </ol>
          }
        />
      </div>
    );
  }
  return (
    <div className="ask-mission">
      <p>
        <strong>{words(ask.input.name)}</strong>
      </p>
      {words(ask.input.goal) && <p className="selectable">{words(ask.input.goal)}</p>}
      {reuse}
    </div>
  );
}

/** Everything the person is asked to allow, in full: nothing is cut off. */
function Detail({ ask, drawn }: { ask: Ask; drawn: Drawn }) {
  const text = (key: string) => (typeof ask.input[key] === "string" ? (ask.input[key] as string) : "");
  if (ask.tool === "switch_model") {
    const from = text("from");
    const why = {
      limit: `${from} reached its limit.`,
      gone: `${from} could not answer.`,
      long: `This chat is too long for ${from}.`,
    }[text("why")];
    const leaves = ask.input.leaves === true;
    const paid = ask.input.paid !== false;
    return (
      <p>
        {why} {text("name")} can go on with this chat.
        {leaves && ` It is not on this computer, so this sends this chat off your computer.`}
        {paid && ` Each use of ${text("name")} is charged. This includes a short model test before switching.`}
      </p>
    );
  }
  const block = (content: string, label: string) => (
    <pre className="mono selectable ask-text" tabIndex={0} aria-label={label}>
      {content}
    </pre>
  );
  const path = text("file_path") || text("notebook_path");

  const planned = plannedFlow(ask);
  if (planned) {
    return (
      <div className="ask-mission">
        {planned.before && <Answer text={planned.before} />}
        <Suggested
          {...drawn}
          noun="step"
          wordsLabel="Read the whole file"
          words={block(planned.file, "The flow file that will be saved")}
        />
        {planned.after && <Answer text={planned.after} />}
      </div>
    );
  }
  if (ask.tool === "ExitPlanMode") {
    return (
      <div className="ask-text" tabIndex={0} aria-label="The plan">
        <Answer text={text("plan")} />
      </div>
    );
  }
  if (COMMANDS.includes(ask.tool)) {
    return (
      <>
        {text("description") && <p className="hint">{text("description")}</p>}
        {block(text("command"), "The command")}
      </>
    );
  }
  if (EDITS.includes(ask.tool)) {
    return (
      <>
        <p className="mono selectable">{path}</p>
        {ask.tool === "Write" && block(text("content"), "What will be written")}
        {ask.tool === "Edit" && (
          <>
            <p className="label">Replace</p>
            {block(text("old_string"), "The text to replace")}
            <p className="label">With</p>
            {block(text("new_string"), "The new text")}
          </>
        )}
        {ask.tool === "NotebookEdit" && block(text("new_source"), "The new cell")}
      </>
    );
  }
  const flow = flowTool(ask.tool);
  if (flow === "propose_mission") return <Plan ask={ask} drawn={drawn} />;
  if (flow === "continue_mission") {
    return (
      <p>
        The mission <strong>{text("name")}</strong>, begun here before. Pieces already done are skipped.
      </p>
    );
  }
  if (flow === "run_flow" || flow === "start_flow") {
    const given = Object.entries((ask.input.inputs ?? {}) as Record<string, unknown>);
    return (
      <>
        <p>
          The flow <strong>{text("name")}</strong>
          {text("model") && (
            <>
              , every step on <span className="mono">{text("model")}</span>
            </>
          )}
        </p>
        {given.length > 0 &&
          block(given.map(([key, value]) => `${key}: ${typeof value === "string" ? value : JSON.stringify(value)}`).join("\n"), "What it is given")}
        <p className="hint">It runs in the background and spends what its steps cost.</p>
      </>
    );
  }
  if (flow === "schedule_flow" || flow === "add_trigger") {
    const given = Object.entries((ask.input.inputs ?? {}) as Record<string, unknown>);
    return (
      <>
        <p>
          The flow <strong>{text("name")}</strong>
          {flow === "schedule_flow" && `, ${text("when")}`}
          {text("after") && (
            <>
              , after <strong>{text("after")}</strong>
            </>
          )}
          {text("folder") && (
            <>
              , for each new file in <span className="mono">{text("folder")}</span>
            </>
          )}
        </p>
        {given.length > 0 &&
          block(given.map(([key, value]) => `${key}: ${typeof value === "string" ? value : JSON.stringify(value)}`).join("\n"), "What it is given")}
        <p className="hint">It runs with nobody watching, and spends what its steps cost each time.</p>
      </>
    );
  }
  if (flow === "write_flow") {
    return (
      <Suggested
        {...drawn}
        noun="step"
        wordsLabel="Read the whole file"
        words={block(text("markdown"), "The flow file that will be saved")}
      />
    );
  }
  const acts = flow === "browser_interact" || flow === "desktop_act";
  const into = acts && INTO[text("action")];
  if (into)
    return (
      <>
        <p>
          {into[0]} {text("name") ? <strong>{text("name")}</strong> : "a box without a name"}
          {text("app") && `, in ${text("app")}`}
        </p>
        {block(text("text"), into[1])}
      </>
    );
  if (acts && text("action") !== "open") return <p>{ask.summary[0]?.toUpperCase() + ask.summary.slice(1)}</p>;
  if (ask.tool === "WebFetch" || ["browser_navigate", "browser_screenshot", "browser_interact", "browser_request_login"].includes(flow ?? ""))
    return block(text("url"), "The address");
  // What it sees of them is in what a yes lets it.
  if (flow === "desktop_list_windows") return null;
  if (["desktop_task", "desktop_note", "desktop_observe", "desktop_launch_app"].includes(flow ?? ""))
    return (
      <>
        <p>
          The app <strong>{text("app")}</strong>
        </p>
        {flow === "desktop_task" && block(text("task"), "What it will do there")}
        {flow === "desktop_note" && block(text("note"), "What to follow there")}
      </>
    );
  if (flow === "do_steps") return block([ask.input.steps].flat().join("\n"), "What it does, one after the other");
  if (ask.tool === "WebSearch" || flow === "browser_search") return block(text("query"), "The search");
  return block(JSON.stringify(ask.input, null, 2), "What it will be given");
}

/** What a yes lets a flow do: it is read before the yes, and kept with the answer. */
function Wants({ wants }: { wants: string[] }) {
  if (wants.length === 0) return null;
  return (
    <div className="ask-wants">
      <p className="label">A yes lets it</p>
      <ul>
        {wants.map((want) => (
          <li key={want}>{want}</li>
        ))}
      </ul>
    </div>
  );
}

const once = (want: string) => want.includes("this once");

/** A question from whoever answers in the chat, and afterwards what was answered. */
export function PermissionCard(props: {
  ask: Ask;
  /** Who is asking: "Claude", "OpenRouter" and so on. */
  who?: string;
  /** What happens once a plan is approved, in a line. */
  goesOn?: string;
  /** What was done, in one line, to stand for the question once it is answered. */
  line?: ReactNode;
  onAnswer: (id: string, allowed: boolean, always?: boolean) => void;
  /** A person's unsent work on suggested flows, kept while they look elsewhere. */
  drafts?: Map<string, Draft>;
  /** Sends a suggestion back with changes. False when the question no longer waits. */
  onRevise?: (id: string, words: string) => Promise<boolean>;
  /** Says something more about a suggestion that has been answered. */
  onFollowUp?: (words: string) => void;
  /** Opens a planned flow on the canvas, in place of having it done here. */
  onCreate?: (flow: Flow) => void;
}) {
  const { ask, who = "Claude", goesOn = "" } = props;
  const plan = ask.tool === "ExitPlanMode";
  const mission = ["propose_mission", "continue_mission"].includes(flowTool(ask.tool) ?? "");
  /** Whether another model is to go on with the chat. */
  const swap = ask.tool === "switch_model";
  const wants = plan
    ? `${who} has a plan`
    : swap
      ? ask.input.leaves === true
        ? "Go on with a model outside this computer?"
        : ask.input.paid !== false
          ? "Go on with a model that is paid by use?"
          : "Go on with another model?"
      : `${who} wants to ${askWords(ask.tool)}`;
  const suggestion = useSuggestion(sourceOf(ask), ask.id, props.drafts);
  const { before, draft } = suggestion;
  const noun: Noun = mission ? "piece" : "step";
  // A flow written over a saved one is read beside it while the question waits.
  const planned = plan && plannedFlow(ask) !== null;
  const writes = flowTool(ask.tool) === "write_flow";
  const overwrites = (writes && ask.input.overwrite === true) || planned;
  const create = planned ? props.onCreate : undefined;
  const replaced = useReplaced(overwrites && !ask.answer && before ? before.meta.name : null);
  /** Whether the person has changed or said something that is not sent. */
  const unsent = !ask.answer && !!props.onRevise && !!before && !!draft && hasWork(before, draft);
  const [opened, setOpened] = useState(false);
  /** The yes is called by what it does. */
  const yes = planned
    ? "Create and go ahead"
    : writes
      ? overwrites
        ? "Apply changes"
        : "Create flow"
      : plan
        ? "Approve and go ahead"
        : mission
          ? "Approve the mission"
          : swap
            ? `Use ${ask.summary}`
            : "Allow";

  /** While the question waits, the changes are its answer; afterwards, the next message. */
  const send = async (changed: Draft) => {
    if (!before) return false;
    const said = draftWords(before, changed, noun);
    if (!ask.answer) {
      const taken = (await props.onRevise?.(ask.id, said)) === true;
      if (!taken) showToast({ kind: "error", text: "That question no longer waits, so nothing was sent." });
      return taken;
    }
    props.onFollowUp!(followUpWords(before.meta.name, said, ask.answer === "allowed", noun));
    suggestion.reset();
    showToast({ kind: "info", text: `Your changes were sent to ${who}.` });
    return true;
  };
  const drawn: Drawn = {
    suggestion,
    who,
    onSend: (ask.answer ? props.onFollowUp : props.onRevise) ? send : undefined,
    picture: !ask.answer || opened,
  };

  if (asksPerson(ask.tool) && Array.isArray(ask.input.questions)) {
    return <Questions key={ask.id} who={who} input={ask.input} done={ask.answer} submitted={ask.responses}
      submit={text => props.onRevise?.(ask.id, text) ?? Promise.resolve(false)}
      skip={() => props.onAnswer(ask.id, false)} />;
  }
  if (ask.answer) {
    return (
      <details className="ask-done" onToggle={(e) => e.target === e.currentTarget && setOpened(e.currentTarget.open)}>
        <summary>
          {props.line ? (
            props.line
          ) : swap ? (
            `${ANSWERS[ask.answer]}: ${askWords(ask.tool)} ${ask.summary}`
          ) : (
            <>
              {ANSWERS[ask.answer]}: {plan ? "the plan" : askWords(ask.tool)}{" "}
              {!plan && <span className="mono">{ask.summary}</span>}
            </>
          )}
        </summary>
        <Detail ask={ask} drawn={drawn} />
        <Wants wants={ask.wants} />
      </details>
    );
  }

  return (
    <div className="ask-card" role="group" aria-label={wants}>
      <p>
        <strong>{wants}</strong>
      </p>
      <Detail ask={ask} drawn={drawn} />
      {suggestion.assignments && <Assignments state={suggestion.assignments}
        revise={props.onRevise ? message => void props.onRevise!(ask.id, message) : undefined} />}
      {replaced && before && <Changes before={replaced.saved} after={before} runs={replaced.runs} />}
      <Wants wants={ask.wants} />
      {mission ? (
        <p className="hint">
          Nothing else is asked while it keeps inside these. It shows on a board beside the chat.
        </p>
      ) : (
        (swap || ask.wants.length > 0) && (
          <p className="hint">
            {flowTool(ask.tool) === "desktop_note"
              ? 'Noon follows it in that app from now on. You delete it under "This computer".'
              : ask.wants.length > 0 && ask.wants.every(once)
                ? "This yes is for this once. Noon asks again the next time."
                : `A yes holds for the rest of this chat${ask.wants.some(once) ? ", but what it says is for this once is asked about again" : ""}.`}
          </p>
        )
      )}
      {ask.risky && (
        <p className="warn">
          This file is outside the working folder, or decides what may run in it.
        </p>
      )}
      {COMMANDS.includes(ask.tool) && (
        <p className="hint">A command can do anything you can do on this computer. Read it first.</p>
      )}
      {plan && (
        <p className="hint">
          {create && "Create flow opens it in the Playground, and you run it when you want. "}
          {planned && "Create and go ahead saves it in the folder. "}
          {goesOn && `${goesOn} `}
          {!planned && "To change the plan, press Change the plan and write what to change in the box below."}
        </p>
      )}
      {unsent && (
        <p className="warn" role="status">
          Not sent yet: {workSummary(before!, draft!)}.
        </p>
      )}
      <div className="mt-2 flex flex-wrap gap-2">
        {unsent && (
          <button type="button" className="btn btn-primary" onClick={() => void send(draft!)}>
            Send my changes
          </button>
        )}
        {create && (
          <button
            type="button"
            className={unsent ? "btn" : "btn btn-primary"}
            disabled={!draft || suggestion.assignments?.blocked}
            onClick={() => create(draft!.flow)}
          >
            Create flow
          </button>
        )}
        <button
          type="button"
          className={`btn ${ask.risky ? "btn-danger" : unsent || create ? "" : "btn-primary"}`}
          disabled={suggestion.assignments?.blocked}
          onClick={() => props.onAnswer(ask.id, true)}
        >
          {unsent ? `${mission ? "Approve" : writes && overwrites ? "Apply" : "Create"} it without my changes` : yes}
        </button>
        <button type="button" className="btn" onClick={() => props.onAnswer(ask.id, false)}>
          {planned || writes ? "Discard" : plan ? "Change the plan" : mission ? "Not now" : swap ? "Stop here" : "Deny"}
        </button>
        {EDITS.includes(ask.tool) && !ask.risky && (
          <button type="button" className="btn btn-quiet" onClick={() => props.onAnswer(ask.id, true, true)}>
            Always allow edits in this chat
          </button>
        )}
      </div>
    </div>
  );
}
