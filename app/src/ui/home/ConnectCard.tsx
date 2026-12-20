import type { ProviderStatus } from "../../api";
import type { ClaudeStatus } from "../../flow/claude";
import type { Settings } from "../../flow/settings";
import { Providers } from "../Providers";
import { Waves } from "../Waves";

/**
 * Where a new person connects their first model. Claude Code is one tile among many,
 * so nobody thinks Noon needs it: Gemini, Codex, a model on this computer
 * or a key all work the same way.
 */
export function ConnectCard(props: {
  claude: ClaudeStatus | null;
  settings: Settings;
  /** Answers, when it can, once the change is on disk: adding a service waits for that. */
  onChange: (patch: Partial<Settings>) => Promise<unknown> | void;
  /** Installs Claude Code, or signs in to it. */
  onClaude: () => void;
  /** The app learns what is ready as soon as something is connected. */
  onStatuses: (found: ProviderStatus[]) => void;
  onHide: () => void;
}) {
  return (
    <section id="home-connect" className="card connect" aria-labelledby="connect-title">
      <Waves />
      <header>
        <h2 id="connect-title">Connect a model</h2>
        <button type="button" className="btn btn-quiet btn-small ml-auto" onClick={props.onHide}>
          Hide
        </button>
      </header>
      <p className="connect-about">
        Every step of a flow runs on a model. Pick any one below and connect it, and you are ready. You can add more
        later, and give each step the one that suits it.
      </p>
      <Providers
        settings={props.settings}
        onChange={props.onChange}
        claude={{ status: props.claude, onPress: props.onClaude }}
        onStatuses={props.onStatuses}
      />
      <p className="hint connect-free">
        New here and want to spend nothing? A free key from OpenRouter, or Ollama on this computer, is enough to start.
      </p>
    </section>
  );
}
