// "Check my setup": everything Noon needs, each as a line that says whether it works,
// and a button to fix it when it does not. Nothing here costs anything or starts a run.

import type { Description, ProviderStatus, ToolState } from "../api";
import { claudeNotice, type ClaudeStatus } from "./claude";
import { testResult } from "./connectors";
import { SAYS, type ConnectorState } from "./connectorStatus";
import { providerInfo, PROVIDERS, type ProviderId } from "./providers";
import { readiness } from "./providerState";

export type CheckTone = "ok" | "problem" | "quiet";

/** What the button on a line does: the screen that fixes it. */
export interface CheckFix {
  kind: "settings" | "browser" | "folder" | "github" | "connector" | "program" | "claude" | "skill";
  label: string;
  /** The connector, program or skill, when the fix is about one. */
  name?: string;
}

export interface Check {
  id: string;
  tone: CheckTone;
  title: string;
  about: string;
  fix?: CheckFix;
}

export interface CheckInput {
  claude: ClaudeStatus | null;
  folder: string;
  folderChosen: boolean;
  /** `null` until it is known. */
  github: boolean | null;
  providers: ProviderStatus[];
  /** What the open flow uses, with how each connector answered. */
  connectors: { name: string; state: ConnectorState | undefined }[];
  programs: ToolState[];
  /** Whether Noon's own browser is there. `null` when the open flow does not need it. */
  browser: boolean | null;
  /** Whether apps can be worked in here. `null` when the open flow works in none. */
  desktop: boolean | null;
}

/** Claude Code has a line of its own, so it is not one of the other providers. */
const known = (id: string) => id !== "claude" && PROVIDERS.some((info) => info.id === id);

/** A provider the person has begun to set up, rather than one they never touched. */
const begun = (status: ProviderStatus) =>
  status.reach === "program" ? status.installed === true : status.hasKey || status.customAddress;

/** The providers other than Claude that have been set up and work: they can do the steps. */
export function readyProviders(statuses: ProviderStatus[]): ProviderStatus[] {
  return statuses.filter(
    (status) =>
      known(status.id) &&
      begun(status) &&
      readiness(providerInfo(status.id as ProviderId), status).tone === "good",
  );
}

/** Whether a provider other than Claude has been set up and works. */
export function otherModelReady(statuses: ProviderStatus[]): boolean {
  return readyProviders(statuses).length > 0;
}

function claudeCheck(claude: ClaudeStatus | null): Check {
  if (!claude) {
    return { id: "claude", tone: "quiet", title: "Checking Claude Code…", about: "It does the work in every step." };
  }
  const notice = claudeNotice(claude, null);
  return notice.ok
    ? { id: "claude", tone: "ok", title: notice.title, about: notice.help }
    : {
        id: "claude",
        tone: "problem",
        title: notice.title,
        about: notice.help,
        fix:
          claude.state === "notFound"
            ? { kind: "claude", label: "Install Claude Code" }
            : claude.state === "signedOut"
              ? { kind: "claude", label: "Sign in" }
              : { kind: "settings", label: "Open Settings" },
      };
}

function providerCheck(status: ProviderStatus): Check {
  const info = providerInfo(status.id as ProviderId);
  const { tone, word } = readiness(info, status);
  if (tone === "good") {
    // A program that is there and signed in is ready. A saved key or address says nothing
    // about whether the server answers: that is only known when a step asks it.
    return info.reach === "program"
      ? { id: `provider:${status.id}`, tone: "ok", title: `${info.label} is ready`, about: info.about }
      : {
          id: `provider:${status.id}`,
          tone: "ok",
          title: `${info.label} is set up`,
          about: `${info.local ? "Its address is saved" : "Its key is saved"}. Whether it answers is only known when a step uses it.`,
        };
  }
  return {
        id: `provider:${status.id}`,
        tone: "problem",
        title: `${info.label} is not ready`,
        about: `${word}.`,
        fix: { kind: "settings", label: "Open Settings" },
      };
}

function connectorCheck({ name, state }: CheckInput["connectors"][number]): Check {
  const id = `connector:${name}`;
  const status = state?.status ?? "unchecked";
  const fix: CheckFix = { kind: "connector", label: "Fix it", name };
  switch (status) {
    case "connected":
      return { id, tone: "ok", title: `${name} is connected`, about: "The flow can use it." };
    case "missing-key":
      return {
        id,
        tone: "problem",
        title: `${name} needs a key`,
        about: `Missing key: ${state!.missing.join(", ")}.`,
        fix,
      };
    case "needs-auth":
      return { id, tone: "problem", title: `${name} needs you to sign in`, about: testResult(status).text, fix };
    case "failed":
      return { id, tone: "problem", title: `${name} does not start`, about: testResult(status).text, fix };
    case "app-removed":
      return { id, tone: "problem", title: `${name} was removed`, about: "Apps were taken out of Noon.", fix };
    default:
      return { id, tone: "quiet", title: `${name}: ${SAYS[status].word.toLowerCase()}`, about: "Not known yet." };
  }
}

function programCheck(program: ToolState): Check {
  const id = `program:${program.name}`;
  const fix: CheckFix = { kind: "program", label: "Set it up", name: program.name };
  if (!program.installed) {
    return { id, tone: "problem", title: `${program.name} is not installed`, about: "A program from GitHub that the flow runs.", fix };
  }
  const lacking = program.env.filter((one) => !one.set).map((one) => one.name);
  if (lacking.length > 0) {
    return { id, tone: "problem", title: `${program.name} needs a value`, about: `Needs ${lacking.join(", ")}.`, fix };
  }
  return { id, tone: "ok", title: `${program.name} is installed`, about: "The flow can run it." };
}

/** A skill the open flow uses that is not on this computer. */
export const missingSkill = ({ name, source }: Description["skills"][number]): Check => ({
  id: `skill:${name}`,
  tone: "problem",
  title: `${name} is not installed`,
  about: source ? `A skill from ${source.repo}.` : "The flow does not say where to get this skill. Look for it under Discover.",
  fix: source ? { kind: "skill", label: "Review and install", name } : undefined,
});

/** Said where a flow reads full pages and there is nothing to read them with. */
export const NO_BROWSER = "This flow opens full pages. Add a browser for that in Settings, under Web and apps.";

const browserCheck = (ready: boolean): Check =>
  ready
    ? { id: "browser", tone: "ok", title: "Noon has a browser of its own", about: "The flow can read full pages with it." }
    : {
        id: "browser",
        tone: "problem",
        title: "No browser to open full pages with",
        about: "The flow reads pages with a browser of Noon’s own.",
        fix: { kind: "browser", label: "Add one" },
      };

/** The same for a flow that works in an app. */
export const NO_DESKTOP = "This flow works in an app on this computer. Turn that on in Settings, under Web and apps.";

const desktopCheck = (ready: boolean): Check =>
  ready
    ? { id: "desktop", tone: "ok", title: "Work in apps is on", about: "The flow can work in the apps it names." }
    : {
        id: "desktop",
        tone: "problem",
        title: "Work in apps is off",
        about: "The flow works in one, and Noon may not do that yet.",
        fix: { kind: "browser", label: "Turn it on" },
      };

/** What the open flow works with, each with how it stands. */
export const toolChecks = ({
  connectors,
  programs,
  browser,
  desktop,
}: Pick<CheckInput, "connectors" | "programs" | "browser" | "desktop">): Check[] => [
  ...connectors.map(connectorCheck),
  ...programs.map(programCheck),
  ...(browser === null ? [] : [browserCheck(browser)]),
  ...(desktop === null ? [] : [desktopCheck(desktop)]),
];

export function checkSetup(input: CheckInput): Check[] {
  const name = input.folder.split(/[\\/]/).filter(Boolean).pop() ?? input.folder;
  return [
    claudeCheck(input.claude),
    input.folderChosen
      ? { id: "folder", tone: "ok", title: `Steps work in ${name}`, about: input.folder }
      : {
          id: "folder",
          tone: "quiet",
          title: `Steps work in ${name}`,
          about: "Noon made this folder for you. You can choose your own.",
          fix: { kind: "folder", label: "Choose a folder" },
        },
    ...input.providers.filter((one) => known(one.id) && begun(one)).map(providerCheck),
    input.github
      ? { id: "github", tone: "ok", title: "GitHub is connected", about: "You can publish flows as a link." }
      : {
          id: "github",
          tone: "quiet",
          title: "GitHub is not connected",
          about: "Only needed to publish a flow as a link. Finding skills and programs needs no account.",
          fix: { kind: "github", label: "Connect" },
        },
    ...toolChecks(input),
  ];
}

/** How many lines need the person, in a sentence. */
export function summarize(checks: Check[]): { problems: number; words: string } {
  const problems = checks.filter((check) => check.tone === "problem").length;
  if (problems === 0) return { problems, words: "Everything that is needed is ready." };
  return { problems, words: problems === 1 ? "1 thing needs you." : `${problems} things need you.` };
}
