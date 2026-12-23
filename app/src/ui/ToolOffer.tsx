import { ReleaseDetails } from "./ReleaseDetails";
import type { ToolCandidate } from "../api";
import { setupWord } from "../flow/tools";
import { Check } from "./fields";
import { CircleAlert, CircleCheck } from "./icons";

const bytesWord = (bytes: number) =>
  bytes < 1024 * 1024 ? `${Math.max(1, Math.round(bytes / 1024))} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;

/**
 * A program from GitHub offered for a step. Everything shown came from a
 * stranger's repository or from a model that read it, so all of it is plain
 * text. Nothing is downloaded before the person approves the plan.
 */
export function ToolOffer(props: {
  tool: ToolCandidate;
  checked: boolean;
  onChange: (on: boolean) => void;
}) {
  const { tool } = props;
  const unusual = tool.setup.some((line) => line.judged === "unusual");
  return (
    <div className="plan-skill plan-tool">
      <Check
        checked={props.checked}
        onChange={props.onChange}
        label={`Add the program ${tool.tool.name}`}
        hint={tool.why}
      />
      <p className="hint selectable">
        {tool.tool.about && <span>{tool.tool.about}. </span>}
        <span className="mono">github.com/{tool.tool.repo}</span>
        <span className="ml-2">commit {tool.tool.ref.slice(0, 7)}</span>
        {tool.stars > 0 && <span className="ml-2">{tool.stars} stars</span>}
        <span className="ml-2">
          {tool.files} files, {bytesWord(tool.bytes)}
        </span>
      </p>
      {tool.tool.release && <ReleaseDetails release={tool.tool.release} />}
      {tool.needs.length > 0 && (
        <p className="hint selectable">It needs from you: {tool.needs.join(", ")}.</p>
      )}
      {tool.warnings.length > 0 && (
        <div className="warn selectable">
          Worth knowing before you add it:
          <ul className="list-disc pl-5">
            {tool.warnings.map((warning) => (
              <li key={warning}>{warning}</li>
            ))}
          </ul>
        </div>
      )}
      <div className="hint selectable">
        {!tool.tool.release && "Setup commands run one at a time on this computer without a shell."}
        <ul className="tool-lines">
          {tool.setup.length === 0 && <li>Nothing: it needs no setup.</li>}
          {tool.setup.map((line) => {
            const { word, tone } = setupWord(line);
            const Mark = tone === "ok" ? CircleCheck : CircleAlert;
            return (
              <li key={line.line} data-tone={tone}>
                <Mark size={14} aria-hidden="true" />
                <code className="mono">{line.line}</code>
                <span>{word}</span>
              </li>
            );
          })}
        </ul>
        Then a step starts it with: <code className="mono">{tool.tool.run}</code>
      </div>
      {unusual && (
        <p className="hint selectable">
          A line above is not a usual install step. You will be asked to agree to it before it runs.
        </p>
      )}
      <details>
        <summary className="hint">Read its README</summary>
        <pre className="mono selectable scroll-box">{tool.readme}</pre>
      </details>
    </div>
  );
}
