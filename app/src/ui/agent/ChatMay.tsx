import { useEffect, useRef, useState } from "react";
import { api, type Allowed } from "../../api";
import { Dialog } from "../Dialog";
import { Check, ShieldCheck } from "../icons";
import { showToast } from "../kit/toasts";

const say = (error: unknown) => showToast({ kind: "error", text: String(error) });

/** Every yes that still holds in a chat, each with the way to take it back. */
export function ChatMay(props: { /** `null` before the first message. */ chat: string | null; onClose: () => void }) {
  const { chat } = props;
  const [all, setAll] = useState<Allowed[] | null>(chat ? null : []);
  const done = useRef<HTMLButtonElement>(null);
  const look = () => (chat ? api.chatAllows(chat).then(setAll) : Promise.resolve());
  useEffect(() => void look().catch(say), [chat]);

  const takeBack = async ({ key }: Allowed) => {
    try {
      await api.chatTakeBack(key);
      await look();
      showToast({ kind: "info", text: "Taken back. Noon asks about it again." });
      // The button that had the keys is gone.
      done.current?.focus();
    } catch (error) {
      say(error);
    }
  };

  return (
    <Dialog
      title="What this chat may do"
      icon={ShieldCheck}
      about="You said yes to these, so Noon does not ask about them again in this chat. To send, buy, publish or delete something on a website or in an app, it asks every time."
      onClose={props.onClose}
      actions={
        <button ref={done} type="button" className="btn btn-primary" onClick={props.onClose}>
          Done
        </button>
      }
    >
      {all === null ? (
        <p className="hint">Looking…</p>
      ) : all.length === 0 ? (
        <p className="hint">Nothing yet. What you allow for the rest of the chat is listed here.</p>
      ) : (
        <ul className="dialog-rows">
          {all.map((one) => (
            <li key={one.key}>
              <Check size={17} />
              <span>{one.says[0].toUpperCase() + one.says.slice(1)}</span>
              <button
                type="button"
                className="btn btn-small"
                aria-label={`Take back: ${one.says}`}
                onClick={() => void takeBack(one)}
              >
                Take back
              </button>
            </li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}
