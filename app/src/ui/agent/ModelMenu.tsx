import { useContext } from "react";
import { chatModel } from "../../flow/chatModel";
import { EFFORT_NAMES, effortsFor, validEffort } from "../../flow/models";
import { nameIn } from "../../flow/modelSearch";
import { ModelMark } from "../art";
import { ChevronDown, Cpu } from "../icons";
import { Menu } from "../kit/Menu";
import { ModelCatalog, ModelFavorites } from "../providerModels";

/** The rest of the starred models are in the window with all of them. */
const MOST_FAVORITES = 7;

/** The button of a message box that says which model answers and how hard it thinks, with the menu to change both. */
export function ModelMenu(props: {
  model: string;
  /** As it was chosen, for whichever model. */
  effort: string;
  onChange: (patch: { model?: string; effort?: string }) => void;
  /** Opens the window with every model. */
  onAll: () => void;
}) {
  const { model, onChange } = props;
  const catalogs = useContext(ModelCatalog);
  const favorites = useContext(ModelFavorites).list;
  const levels = effortsFor(model);
  const effort = validEffort(model, props.effort);
  const nameOf = (id: string) => nameIn(id, catalogs);
  return (
    <Menu
      trigger={
        <button
          type="button"
          className="foot-mode foot-model"
          aria-label={`Model: ${nameOf(model)}${levels.length ? `, effort: ${effort ? EFFORT_NAMES[effort] : "Default"}` : ""}`}
          title={`${chatModel(model).name}: ${nameOf(model)}. Change the model or how hard it thinks.`}
        >
          <span>{nameOf(model)}</span>
          {levels.length > 0 && <span className="foot-effort">{effort ? EFFORT_NAMES[effort] : "Default"}</span>}
          <ChevronDown size={13} aria-hidden="true" />
        </button>
      }
      entries={[
        ...(levels.length
          ? [
              { id: "effort", label: "Effort", head: true, run: () => {} },
              ...[undefined, ...levels].map((level) => ({
                id: `effort:${level ?? ""}`,
                label: level ? EFFORT_NAMES[level] : "Default",
                checked: effort === level,
                run: () => onChange({ effort: level ?? "" }),
              })),
              null,
            ]
          : []),
        { id: "model", label: "Model", head: true, run: () => {} },
        ...[...new Set([model, ...favorites])].slice(0, MOST_FAVORITES).map((each) => ({
          id: each,
          label: nameOf(each),
          icon: <ModelMark model={each} />,
          checked: each === model,
          run: () => onChange({ model: each }),
        })),
        { label: "All models…", icon: <Cpu size={16} />, run: props.onAll },
      ]}
    />
  );
}
