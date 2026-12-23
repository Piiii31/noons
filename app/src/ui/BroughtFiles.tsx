import type { BuiltFile } from "../api";
import { sizeText } from "../flow/pack";
import { Section } from "./Dialog";

/** What opening a shared flow would write on this computer. */
export function BroughtFiles(props: { files: BuiltFile[]; folder: string }) {
  const refused = props.files.filter((file) => file.left_out !== null);
  return (
    <Section title="Files it brings">
      <p className="warn">
        These were written by someone else. Opening puts them in a new folder inside{" "}
        <code className="mono wrap-anywhere">{props.folder}</code>, and Noon works there. Opening runs
        none of them, but a step you run later may, if it is allowed to run commands.
      </p>
      <ul className="dialog-rows scroll-box">
        {props.files.map((file) => (
          <li key={file.path}>
            <code className="mono">{file.path}</code>
            <span className="hint">{sizeText(file.bytes)}</span>
          </li>
        ))}
      </ul>
      {refused.length > 0 && (
        <div className="bad" role="alert">
          <p>This file cannot be opened:</p>
          <ul>
            {refused.map((file) => (
              <li key={file.path}>
                {file.path}: {file.left_out}
              </li>
            ))}
          </ul>
        </div>
      )}
    </Section>
  );
}
