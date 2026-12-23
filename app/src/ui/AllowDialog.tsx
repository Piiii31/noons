import { GROUPS, type Group } from "../flow/permissions";
import { Allowed } from "./Allowed";
import { Dialog } from "./Dialog";
import { ShieldCheck } from "./icons";

/** A step card never turns on a permission by itself: it asks here first. */
export function AllowDialog(props: {
  /** The card that needs them. */
  card: string;
  needs: Group[];
  onCancel: () => void;
  /** Adds the step and leaves what steps may do as it is. */
  onWithout: () => void;
  onAllow: () => void;
}) {
  return (
    <Dialog
      title={`Allow what “${props.card}” needs?`}
      icon={ShieldCheck}
      tone="amber"
      about="This is a setting of the whole flow, so every step in it will be able to do this. You can turn it off again under Run settings."
      onClose={props.onCancel}
      actions={
        <>
          <button type="button" className="btn" onClick={props.onCancel}>
            Cancel
          </button>
          <button type="button" className="btn" onClick={props.onWithout}>
            Add without allowing
          </button>
          <button type="button" className="btn btn-primary" onClick={props.onAllow}>
            Allow and add
          </button>
        </>
      }
    >
      <Allowed tools={props.needs.flatMap((group) => GROUPS[group])} beyond={false} />
    </Dialog>
  );
}
