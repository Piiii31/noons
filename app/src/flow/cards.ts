// The cards that hang under a step, like n8n's: the model it asks and each
// connector it may use, with what that connector is for and whether it answers.

import { brandOf, type Brand } from "./connectors";
import { SAYS, usedBy, type ConnectorState, type Status } from "./connectorStatus";
import { bodyOf } from "./graph";
import { effortWords, family, modelName, type Family } from "./models";
import type { ProviderUse } from "./providerState";
import { providerInfo, splitModel, type ProviderId } from "./providers";
import type { Flow, FlowNode, Graph, McpServer } from "./types";

interface Known {
  label: string;
  /** What it is generally for, in a few words. It is not the connector's own
   *  list of tools, which only the connector knows: a step may use any of them. */
  can: string[];
  /** It can send, post, edit or pay, which cannot be taken back. */
  changes: boolean;
}

const KNOWN: Record<Brand, Known> = {
  gmail: { label: "Gmail", can: ["Read mail", "Send mail"], changes: true },
  calendar: { label: "Google Calendar", can: ["Read events", "Add events"], changes: true },
  drive: { label: "Google Drive", can: ["Find files", "Read files"], changes: false },
  github: { label: "GitHub", can: ["Read code", "Open issues and pull requests"], changes: true },
  slack: { label: "Slack", can: ["Read messages", "Post messages"], changes: true },
  linear: { label: "Linear", can: ["Read issues", "Update issues"], changes: true },
  stripe: { label: "Stripe", can: ["Read customers", "Charge and refund"], changes: true },
  sentry: { label: "Sentry", can: ["Read errors", "Update issues"], changes: true },
  notion: { label: "Notion", can: ["Read pages", "Edit pages"], changes: true },
  figma: { label: "Figma", can: ["Read designs"], changes: false },
  context7: { label: "Library docs", can: ["Look up library docs"], changes: false },
  playwright: { label: "A separate browser", can: ["Open web pages", "Click and type"], changes: true },
  claude: { label: "Claude", can: [], changes: false },
};

/** The company's name when the connector's address proves whose it is, else the
 *  name the flow gave it: a name alone proves nothing. */
export function labelOf(name: string, config: unknown): string {
  const brand = brandOf(config);
  return brand ? KNOWN[brand].label : name;
}

export function reachOf(config: unknown): { can: string[]; changes: boolean } {
  const brand = brandOf(config);
  return brand ? { can: KNOWN[brand].can, changes: KNOWN[brand].changes } : { can: [], changes: false };
}

export interface ToolCard {
  name: string;
  label: string;
  config?: unknown;
  can: string[];
  changes: boolean;
  status: Status;
  tone: "ok" | "bad" | "quiet";
  /** The keys that are nowhere to be found. */
  missing: string[];
}

function cardFor(name: string, servers: McpServer[], states: Record<string, ConnectorState | undefined>): ToolCard {
  const config = servers.find((server) => server.name === name)?.config;
  const state = states[name];
  // Until the connector has answered, it is being checked.
  const status = state?.status ?? "checking";
  return {
    name,
    label: labelOf(name, config),
    config,
    ...reachOf(config),
    status,
    tone: SAYS[status].tone,
    missing: state?.missing ?? [],
  };
}

/** A card for each connector a step has. Only agents and debates have any. */
export function toolCards(
  node: FlowNode,
  servers: McpServer[],
  states: Record<string, ConnectorState | undefined>,
): ToolCard[] {
  return usedBy(node).map((name) => cardFor(name, servers, states));
}

export interface ModelCard {
  provider: string;
  providerId: ProviderId;
  /** The name as the flow has it, for the picture. */
  id: string;
  model: string;
  /** Which drawing the model gets. */
  family: Family;
  /** "Low effort", when it is set and the model has it. */
  effort?: string;
  /** `bad` when its provider is not set up, so the step could not run. */
  tone: "ok" | "bad";
  /** What is missing, when it is bad. */
  problem?: string;
}

/** The model a step asks. Only a step that asks one on its own has a card. */
export function modelCard(
  node: FlowNode,
  fallback: string,
  providers: Record<string, ProviderUse | undefined> = {},
): ModelCard | null {
  if (node.type !== "agent") return null;
  const id = node.model ?? fallback;
  const { provider } = splitModel(id);
  // A provider that has not been looked at yet is not called bad.
  const use = providers[provider];
  const bad = use !== undefined && !use.ready;
  return {
    tone: bad ? "bad" : "ok",
    problem: bad ? use.word : undefined,
    provider: providerInfo(provider).label,
    providerId: provider,
    id,
    model: modelName(id),
    family: family(id),
    effort: effortWords(id, node.effort),
  };
}

export interface Use {
  name: string;
  label: string;
  config?: unknown;
  /** Set when this is the provider of a model, not a connector. */
  provider?: ProviderId;
  /** What to say in place of the word a connector's status has. */
  word?: string;
  status: Status;
  tone: "ok" | "bad" | "quiet";
}

const everyStep = (graph: Graph): FlowNode[] =>
  graph.nodes.flatMap((node) => {
    const inside = bodyOf(node);
    return inside ? [node, ...everyStep(inside)] : [node];
  });

/** The models a step names itself. A step that names none uses whatever Claude Code does. */
function modelsOf(node: FlowNode): (string | undefined)[] {
  switch (node.type) {
    case "agent":
    case "split":
    case "merge":
      return [node.model];
    case "debate":
      return [...node.participants.map((speaker) => speaker.model), node.judge_model];
    case "loop":
      return [node.judge_model];
    default:
      return [];
  }
}

/** Whether any step would ask Claude: one that names a Claude model, or names none. A role such
 *  as `strong` is not Claude's: it is whatever the person chose. */
export const asksClaude = (flow: Flow): boolean =>
  everyStep(flow.graph)
    .flatMap(modelsOf)
    .some((model) => model !== "strong" && model !== "cheap" && splitModel(model).provider === "claude");

/** The connectors the steps of a flow use, each once, then the providers of its models. */
export function flowUses(
  flow: Flow,
  states: Record<string, ConnectorState | undefined>,
  providers: Record<string, ProviderUse | undefined> = {},
): Use[] {
  const steps = everyStep(flow.graph);
  const names = [...new Set(steps.flatMap(usedBy))];
  const connectors: Use[] = names.map((name) => {
    const { label, config, status, tone } = cardFor(name, flow.meta.requires.mcp, states);
    return { name, label, config, status, tone };
  });
  // Claude is how every flow worked before, so it is not listed.
  const named = [
    ...new Set(steps.flatMap(modelsOf).flatMap((model) => (model ? [splitModel(model).provider] : []))),
  ].filter((id) => id !== "claude");
  const models: Use[] = named.map((id) => {
    const use = providers[id];
    const bad = use !== undefined && !use.ready;
    return {
      name: `provider:${id}`,
      label: providerInfo(id).label,
      provider: id,
      status: bad ? "needs-auth" : "connected",
      tone: bad ? "bad" : "ok",
      word: bad ? use.word : undefined,
    };
  });
  return [...connectors, ...models];
}

/** "Gmail, Google Calendar and Slack". */
export function usesWords(uses: Use[]): string {
  const labels = uses.map((use) => use.label);
  if (labels.length < 2) return labels.join("");
  return `${labels.slice(0, -1).join(", ")} and ${labels[labels.length - 1]}`;
}
