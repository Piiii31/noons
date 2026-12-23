import { useEffect, useState, type FormEvent } from "react";
import { api } from "../api";
import { Dialog } from "./Dialog";
import { Field } from "./fields";
import { FolderPlus } from "./icons";

/** Makes a folder to work in. */
export function NewFolderDialog(props: { onMade: (folder: string) => void; onClose: () => void }) {
  const [name, setName] = useState("");
  const [parent, setParent] = useState("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.defaultFolder().then(setParent, (e) => setError(String(e)));
  }, []);

  const make = (event?: FormEvent) => {
    event?.preventDefault();
    if (!name.trim() || !parent) return;
    api.folderNew(parent, name.trim()).then(props.onMade, (e) => setError(String(e)));
  };

  return (
    <Dialog
      title="New folder"
      icon={FolderPlus}
      about="A place for your steps to work in."
      onClose={props.onClose}
      actions={
        <>
          <button type="button" className="btn" onClick={props.onClose}>
            Cancel
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={!name.trim() || !parent}
            onClick={() => make()}
          >
            Create and open
          </button>
        </>
      }
    >
      <form onSubmit={make}>
        <Field label="Name">
          <input className="field" autoFocus value={name} onChange={(e) => setName(e.target.value)} />
        </Field>
      </form>
      <p className="label">Inside</p>
      <p className="mono selectable">{parent}</p>
      <button
        type="button"
        className="btn btn-small mt-1"
        onClick={() => api.pickFolder(parent).then((picked) => picked && setParent(picked))}
      >
        Choose another place…
      </button>
      {error && <p className="bad selectable mt-2">{error}</p>}
    </Dialog>
  );
}
