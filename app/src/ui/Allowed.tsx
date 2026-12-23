import { permissionRows, permissionSentence } from "../flow/permissions";
import { Check, TriangleAlert } from "./icons";

/** What a flow's steps may do, in words, with the exact rules one press away. */
export function Allowed(props: { tools: string[]; /** Some steps can do more than the list says. */ beyond: boolean }) {
  const { tools } = props;
  if (tools.length === 0) return <p className="hint">{permissionSentence([], props.beyond)}</p>;
  return (
    <>
      <ul className="dialog-rows">
        {permissionRows(tools).map(({ label, hint, harm }) => (
          <li key={label} data-tone={harm ? "danger" : "ok"}>
            {harm ? <TriangleAlert size={17} /> : <Check size={17} />}
            <span>
              <strong>
                {harm && <span className="sr-only">Careful: </span>}
                {label}
              </strong>
              <span className="hint block">{hint}</span>
            </span>
          </li>
        ))}
      </ul>
      <details className="dialog-more">
        <summary>Show details</summary>
        <p className="mono selectable">{tools.join("\n")}</p>
      </details>
    </>
  );
}
