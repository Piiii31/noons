import { actionWords } from "../../flow/actions";
import { ANSWERS, type Answered, type ChatItem } from "../../flow/chat";
import { Check, X } from "../icons";

type Tool = Extract<ChatItem, { type: "tool" }>;

/** An action in one plain line: "Read books.toscrape.com", and what the person said to it. */
export function ActionLine({ tool, answer }: { tool: Pick<Tool, "name" | "summary" | "state">; answer?: Answered | null }) {
  const { did, what } = actionWords(tool);
  const Mark = answer === "denied" || answer === "unanswered" ? X : Check;
  return (
    <span className="action-line">
      {tool.state === "running" && <span className="sr-only">Now: </span>}
      <span>
        {did} {what && <span className="action-what">{what}</span>}
      </span>
      {answer && (
        <span className="action-mark" data-answer={answer}>
          <Mark size={12} aria-hidden="true" /> {ANSWERS[answer]}
        </span>
      )}
    </span>
  );
}

/** An action nobody was asked about. It opens when its line does not say all of it. */
export function Action({ tool }: { tool: Tool }) {
  const line = <ActionLine tool={tool} answer={tool.answer} />;
  const { what } = actionWords(tool);
  if (what === tool.summary && what.length <= 60) return <p className="ask-done">{line}</p>;
  return (
    <details className="ask-done">
      <summary>{line}</summary>
      <p className="mono selectable ask-text">{tool.summary}</p>
    </details>
  );
}
