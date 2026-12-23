import { useEffect, useState } from "react";
import { api, type SignIn } from "../api";
import { SettingRow } from "./kit/SectionCard";
import { showToast } from "./kit/toasts";

const say = (error: unknown) => showToast({ kind: "error", text: String(error) });

/** The sites the person signed in to for Noon's browser, once there is one. */
export function SignIns() {
  const [all, setAll] = useState<SignIn[]>([]);
  const [busy, setBusy] = useState(false);
  const look = () => api.reachSignIns().then(setAll, say);
  useEffect(() => void look(), []);
  const forget = async ({ id, site }: SignIn) => {
    setBusy(true);
    await api
      .reachForgetSignIn(id)
      .then(() => showToast({ kind: "done", text: `The sign-in to ${site} is deleted from this computer.` }), say);
    await look();
    setBusy(false);
  };
  if (all.length === 0) return null;
  return (
    <>
      <h3 className="set-group">Sites you signed in to for Noon</h3>
      <p className="hint">
        Kept on this computer, apart from your own browser, and used only in the folder it was made for. Noon asks
        before a chat uses one.
      </p>
      {all.map((one) => (
        <SettingRow key={one.id} label={one.site} hint={`For ${one.folder}, since ${new Date(one.at).toLocaleDateString()}`}>
          <button
            type="button"
            className="btn btn-small"
            aria-label={`Forget the sign-in to ${one.site}`}
            disabled={busy}
            onClick={() => void forget(one)}
          >
            Forget
          </button>
        </SettingRow>
      ))}
    </>
  );
}
