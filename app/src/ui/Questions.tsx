import { useId, useState } from "react";

type Question = { question: string; multiSelect?: boolean; options?: Array<{ label: string; description?: string }> };
export type Response = { selected: string[]; note: string };

export function answersFor(questions: Question[], answers: Response[]) {
  return Object.fromEntries(questions.map(({question}, index) => {
    const answer = answers[index];
    return [question.trim(), [answer?.selected.join(", "), answer?.note.trim()].filter(Boolean).join("\n")];
  }));
}

function submittedAnswer(text: string | undefined, key: string) {
  if (!text) return "";
  try {
    const value = JSON.parse(text)[key.trim()];
    return typeof value === "string" ? value : "";
  } catch { return ""; }
}

/** A plain chat reply may end with choices instead of a tool request. */
export function writtenChoice(message: string): Question | null {
  const lines = message.trim().split("\n").map(line => line.trim()).filter(Boolean);
  const start = lines.findLastIndex(line => /[?؟]\*{0,2}$/.test(line));
  const choices = lines.slice(start + 1);
  if (start < 0 || choices.length < 2 || choices.length > 8 || message.includes("```")) return null;
  const options = choices.map(line => line.match(/^(?:\d{1,2}[.)]|[A-H][.)]|[-*])\s+(.{1,180})$/i)?.[1]);
  if (options.some(label => !label)) return null;
  return {question: lines[start].replace(/\*\*/g,""), options: options.map(label => ({ label: label!.replace(/\*\*/g,"") }))};
}

export function WrittenChoice({message, who, send}: {message:string; who:string; send:(answer:string)=>void}) {
  const [closed, close] = useState(false);
  const q = writtenChoice(message);
  if (!q || closed) return null;
  return <Questions input={{questions:[q]}} who={who} done={null} skip={() => close(true)}
    submit={async text => {
      send(submittedAnswer(text,q.question));
      close(true);
      return true;
    }} />;
}

export function Questions({ input, who, submitted, done, submit, skip }: {
  input: Record<string, unknown>; who: string; submitted?: string; done: string | null;
  submit: (text: string) => Promise<boolean>; skip: () => void;
}) {
  const id = useId();
  const questions = input.questions as Question[];
  const [answers, change] = useState<Response[]>(() => questions.map(() => ({ selected: [], note: "" })));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(false);
  if (done) return <details className="ask-done">
    <summary>{done === "revised" ? "Answers submitted" : done === "elsewhere" ? "Answered on another device" : "Questions skipped"}</summary>
    {questions.map(({question}) => <p key={question}><strong>{question}</strong> {submittedAnswer(submitted,question)}</p>)}
  </details>;
  const result = answersFor(questions, answers);
  const text = JSON.stringify(result);
  const tooLong = new TextEncoder().encode(text).length > 32000;
  return <form className="ask-card noon-questions" aria-label={who + " has questions"} onSubmit={async e => {
    e.preventDefault();
    if (busy || tooLong || !Object.values(result).every(Boolean)) return;
    setBusy(true);
    try { setError(!await submit(text)); } catch { setError(true); } finally { setBusy(false); }
  }}>
    <strong>{who} needs your input</strong>
    {questions.map((q, i) => {
      const answer = answers[i];
      const patch = (value: Partial<Response>) => change(old => old.map((a, n) => i === n ? {...a, ...value} : a));
      return <fieldset key={q.question} disabled={busy}>
        <legend>{q.question}</legend>
        {Array.isArray(q.options) && q.options.map((option, n) => {
          if (typeof option?.label !== "string" || !option.label.trim()) return null;
          const label = option.label.trim();
          const selected = answer.selected.includes(label);
          return <label key={n} data-selected={selected}>
            <input type={q.multiSelect ? "checkbox" : "radio"} name={id + i} checked={selected}
              onChange={() => patch({selected: q.multiSelect
                ? selected ? answer.selected.filter(x => x !== label) : [...answer.selected, label]
                : [label]})} />
            <span>{label}{typeof option.description === "string" && <small>{option.description}</small>}</span>
          </label>;
        })}
        {!q.multiSelect && answer.selected.length > 0 && <button className="btn btn-small" type="button" onClick={() => patch({selected: []})}>Clear choice</button>}
        <textarea className="field" aria-label={"Your answer to " + q.question} rows={2}
          placeholder={answer.selected.length ? "Add details (optional)" : "Write your own answer"}
          value={answer.note} onChange={e => patch({note: e.target.value})} />
      </fieldset>;
    })}
    {(error || tooLong) && <p role="alert">{tooLong ? "Shorten your answers before sending." : "The answers could not be sent. Check that the question is still open."}</p>}
    <div className="row">
      <button className="btn btn-primary" disabled={busy || tooLong || !Object.values(result).every(Boolean)}>Submit answers</button>
      <button type="button" className="btn" disabled={busy} onClick={skip}>Skip</button>
    </div>
  </form>;
}
