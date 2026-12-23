import { useEffect, useState } from "react";
import { api, type GithubAccount, type Published } from "../api";
import type { Flow } from "../flow/types";
import { Dialog } from "./Dialog";
import { CircleCheck, Copy, ExternalLink, Globe } from "./icons";
import { showToast } from "./kit/toasts";

/** Reads out the flow as it would be published, then publishes it as a Gist. */
export function PublishDialog(props: {
  flow: Flow;
  folder: string;
  onClose: () => void;
  /** Opens what makes a new token. */
  onReconnect: () => void;
}) {
  const [text, setText] = useState<string | null>(null);
  const [unknown, setUnknown] = useState<string[]>([]);
  const [account, setAccount] = useState<GithubAccount | null>(null);
  const [isPublic, setPublic] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<Published | null>(null);

  useEffect(() => {
    let live = true;
    api.flowMarkdown(props.flow, props.folder).then(
      (shared) => {
        if (!live) return;
        setText(shared.text);
        setUnknown(shared.unknown_skills);
      },
      (e) => live && setError(String(e)),
    );
    api.githubAccount().then(
      (a) => live && setAccount(a),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [props.flow, props.folder]);

  const publish = async () => {
    setBusy(true);
    setError(null);
    try {
      setDone(await api.publishFlow(props.flow, props.folder, isPublic));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const name = props.flow.meta.name;

  if (done) {
    return (
      <Dialog
        title="Published to GitHub"
        icon={CircleCheck}
        about={`${name} is on GitHub as a ${done.public ? "public" : "secret"} Gist. ${
          done.public ? "It is listed on your profile." : "Only people who have the link can read it."
        }`}
        onClose={props.onClose}
        actions={
          <button type="button" className="btn btn-primary" onClick={props.onClose}>
            Done
          </button>
        }
      >
        <p className="mono selectable">{done.url}</p>
        <p className="mt-2 flex flex-wrap gap-2">
          <button
            type="button"
            className="btn"
            onClick={() => {
              void navigator.clipboard.writeText(done.url);
              showToast({ kind: "done", text: "Link copied." });
            }}
          >
            <Copy size={15} aria-hidden="true" /> Copy the link
          </button>
          <button
            type="button"
            className="btn"
            onClick={() => api.openGithubLink(done.url).catch((e) => setError(String(e)))}
          >
            <ExternalLink size={15} aria-hidden="true" /> Open on GitHub
          </button>
        </p>
        {error && (
          <p className="bad selectable mt-2" role="alert">
            {error}
          </p>
        )}
        <p className="hint mt-2">
          Whoever has the link can copy the text from that page and paste it into Noon.
        </p>
      </Dialog>
    );
  }

  return (
    <Dialog
      title="Publish to GitHub"
      icon={Globe}
      about={`This puts ${name} on GitHub as a Gist: one file that you can send as a link, and that anyone can paste into Noon.${
        account ? ` It goes to the account ${account.login}.` : ""
      }`}
      onClose={props.onClose}
      actions={
        <>
          <button type="button" className="btn" onClick={props.onClose}>
            Cancel
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={!text || busy || account?.can_publish === false}
            onClick={() => void publish()}
          >
            {busy ? "Publishing…" : "Publish"}
          </button>
        </>
      }
    >
      <fieldset className="publish-choice">
        <legend>Who can read it</legend>
        <label>
          <input type="radio" name="who" checked={!isPublic} onChange={() => setPublic(false)} />
          <span>
            <strong>Only people with the link</strong>
            <span className="hint block">A secret Gist. It is not listed, but a link opens it.</span>
          </span>
        </label>
        <label>
          <input type="radio" name="who" checked={isPublic} onChange={() => setPublic(true)} />
          <span>
            <strong>Everyone</strong>
            <span className="hint block">A public Gist, listed on your GitHub profile.</span>
          </span>
        </label>
      </fieldset>

      <p className="warn mt-3">
        Read it first. The file holds the flow only: its steps, what each is told, its questions and
        where its skills come from. It holds none of your files, runs or answers, and not your token.
        {unknown.length > 0 &&
          ` These skills have no known source, so anyone who opens it cannot install them: ${unknown.join(", ")}.`}
      </p>
      <details className="dialog-more mt-2">
        <summary>Read exactly what will be published</summary>
        <pre className="mono selectable scroll-box" tabIndex={0} aria-label="The text that will be published">
          {text ?? "Preparing…"}
        </pre>
      </details>

      {account?.can_publish === false && (
        <p className="bad mt-3" role="alert">
          This token cannot create Gists.{" "}
          <button type="button" className="link" onClick={props.onReconnect}>
            Make a new one
          </button>
        </p>
      )}
      {error && (
        <p className="bad selectable mt-3" role="alert">
          {error}
          {/token/i.test(error) && (
            <>
              {" "}
              <button type="button" className="link" onClick={props.onReconnect}>
                Connect again
              </button>
            </>
          )}
        </p>
      )}
      <p className="sr-only" aria-live="polite">
        {busy ? "Publishing" : ""}
      </p>
    </Dialog>
  );
}
