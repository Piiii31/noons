import { getVersion } from "@tauri-apps/api/app";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { isService } from "../flow/providers";
import { api, type ProviderStatus } from "../api";
import { WAIT_CHOICES } from "../flow/limits";
import { COSTS, DEFAULTS, type Settings as Chosen } from "../flow/settings";
import { Accounts } from "../ui/Accounts";
import { ProviderAccountsPanel } from "../ui/ProviderAccounts";
import { Dialog } from "../ui/Dialog";
import { Providers } from "../ui/Providers";
import { NumberField } from "../ui/fields";
import { AUTOMATIC_READER, ModelPicker } from "../ui/pickers";
import { GithubConnect } from "../ui/GithubConnect";
import { GithubMark } from "../ui/GithubMark";
import {
  Bell,
  BellDuo,
  Cpu,
  Database,
  DatabaseDuo,
  Globe,
  GlobeDuo,
  Palette,
  PaletteDuo,
  Search,
  ShieldCheck,
  ShieldCheckDuo,
  SlidersHorizontal,
  SlidersHorizontalDuo,
  Trash2,
  Undo2,
  Users,
  type IconType,
} from "../ui/icons";
import { Switch } from "../ui/kit/controls";
import { Segmented } from "../ui/kit/Segmented";
import { PageHead } from "../ui/kit/Page";
import { SectionCard, SettingRow } from "../ui/kit/SectionCard";
import { showToast } from "../ui/kit/toasts";
import { findSettings, sectionName, SECTIONS, type Findable, type SectionId } from "../ui/settingsNav";
import { SpentSoFar } from "../ui/SpentSoFar";
import { ThemePicker } from "../ui/ThemePicker";
import { TokenSaver } from "../ui/TokenSaver";
import { WebAndApps } from "../ui/WebAndApps";

interface Props {
  settings: Chosen;
  /** Where steps work, chosen or not. */
  folder: string;
  /** Answers, when it can, once the change is on disk. */
  onChange: (patch: Partial<Chosen>) => Promise<unknown> | void;
  onPickFolder: () => void;
  /** What the app says about Claude Code. */
  claude: ReactNode;
  claudeState?: import("../flow/claude").ClaudeStatus | null;
  onChooseClaude?: () => void;
  onCheckClaude?: () => void;
  /** Told what each provider is like once a key is saved or a program signed in. */
  onProviders: (found: ProviderStatus[]) => void;
  /** The section to open, when a button elsewhere points at one. */
  at?: SectionId;
  /** Said once it is open, so the next visit starts at the first one. */
  onArrived?: () => void;
}

const say = (error: unknown) => showToast({ kind: "error", text: String(error) });

/** Puts the keyboard on one setting of a section, which it finds by its words. */
function pointAt(section: HTMLElement, words: string) {
  const named = [...section.querySelectorAll<HTMLElement>("h2, h3, strong, button, .set-name, .switch-row label > span")].find(
    (each) => each.textContent?.trim() === words,
  );
  const row = named?.closest<HTMLElement>("button, .set-row, .switch-row");
  const control = row?.matches("button")
    ? row
    : (row?.querySelector<HTMLElement>("input:checked") ?? row?.querySelector<HTMLElement>("input, select, button"));
  const target = control ?? named;
  if (!target) return;
  if (!control) target.tabIndex = -1;
  target.focus({ preventScroll: true });
  (row ?? target).scrollIntoView({ block: "center" });
}

const NAV_ICONS: Record<SectionId, ReactNode> = {
  appearance: <Palette size={16} aria-hidden="true" />,
  defaults: <SlidersHorizontal size={16} aria-hidden="true" />,
  notifications: <Bell size={16} aria-hidden="true" />,
  providers: <Cpu size={16} aria-hidden="true" />,
  web: <Globe size={16} aria-hidden="true" />,
  accounts: <Users size={16} aria-hidden="true" />,
  spending: <ShieldCheck size={16} aria-hidden="true" />,
  github: <GithubMark size={15} />,
  advanced: <Database size={16} aria-hidden="true" />,
};

const icon = (Icon: IconType) => <Icon size={19} aria-hidden="true" />;

export function Settings({ settings, folder, onChange, onPickFolder, claude, claudeState, onCheckClaude, onProviders, at, onArrived }: Props) {
  const [version, setVersion] = useState("");
  const [asking, setAsking] = useState<"history" | "reset" | null>(null);
  // The added services as the app has them: the key list is read again when they change.
  const [added, setAdded] = useState("");
  const [active, setActive] = useState<SectionId>(at ?? SECTIONS[0].id);
  const [query, setQuery] = useState("");
  /** The setting to point at once its section is drawn. */
  const [wanted, setWanted] = useState<Findable | null>(null);
  const page = useRef<HTMLElement>(null);

  useEffect(() => {
    getVersion().then(setVersion, say);
  }, []);

  const open = (id: SectionId) => {
    setQuery("");
    setActive(id);
  };
  const go = (one: Findable) => {
    open(one.section);
    setWanted(one);
  };

  useEffect(() => {
    page.current?.scrollTo(0, 0);
  }, [active]);

  useEffect(() => {
    if (!wanted) return;
    const section = document.getElementById(wanted.section);
    if (section) pointAt(section, wanted.under ?? wanted.name);
    if (section && wanted.under) {
      // A setting inside a card is drawn only once the card is open.
      const card = document.activeElement as HTMLElement | null;
      if (card?.getAttribute("aria-expanded") === "false") card.click();
      requestAnimationFrame(() => pointAt(section, wanted.name));
    }
    setWanted(null);
  }, [wanted]);

  // Opened from a button that points at one section, such as "Add other models".
  useEffect(() => {
    if (!at) return;
    open(at);
    onArrived?.();
  }, [at]);

  const searching = query.trim() !== "";
  const hits = findSettings(query);
  /** The sections stay drawn while hidden, so a key half typed in one is not lost. */
  const part = (id: SectionId) => ({ id, title: sectionName(id), hidden: searching || active !== id });

  const confirm = () => {
    if (asking === "history") {
      api
        .historyClear()
        .then(() => showToast({ kind: "done", text: "Run history cleared." }), say);
    } else {
      // The welcome is for a new person, not a reset one.
      onChange({ ...DEFAULTS, welcomeDone: settings.welcomeDone });
      showToast({ kind: "done", text: "Settings are back to how they came." });
    }
    setAsking(null);
  };

  return (
    <main ref={page} className="screen settings">
      <PageHead title="Settings" about="Make Noon yours. Every change is saved as you make it." />

      <div className="set-layout">
        <nav className="set-nav" aria-label="Settings sections">
          <form
            onSubmit={(event) => {
              event.preventDefault();
              if (hits[0]) go(hits[0]);
            }}
          >
            <label className="search">
              <Search size={16} aria-hidden="true" />
              <input
                type="search"
                aria-label="Search the settings"
                placeholder="Search settings"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
              />
            </label>
          </form>
          <ul>
            {SECTIONS.map(({ id, name }) => (
              <li key={id}>
                <a
                  href={`#${id}`}
                  aria-current={active === id && !searching ? "true" : undefined}
                  onClick={(event) => {
                    event.preventDefault();
                    open(id);
                  }}
                >
                  {NAV_ICONS[id]}
                  <span>{name}</span>
                </a>
              </li>
            ))}
          </ul>
        </nav>

        <div className="set-sections">
          {searching && (
            <section className="set-card" aria-label="Settings found">
              <p className="hint" role="status">
                {hits.length === 0
                  ? `No setting matches “${query.trim()}”.`
                  : hits.length === 1
                    ? "1 setting found"
                    : `${hits.length} settings found`}
              </p>
              <ul className="set-hits">
                {hits.map((one) => (
                  <li key={one.section + one.name}>
                    {/* The search keeps the keyboard until the setting takes it, so it lands with its ring showing. */}
                    <button type="button" onMouseDown={(event) => event.preventDefault()} onClick={() => go(one)}>
                      <strong>{one.name}</strong>
                      <span className="hint">{sectionName(one.section)}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          )}
          <SectionCard {...part("appearance")} about="How Noon looks and moves." icon={icon(PaletteDuo)} tone="rose">
            <SettingRow label="Theme" stacked>
              <ThemePicker value={settings.theme} onChange={(theme) => onChange({ theme })} />
            </SettingRow>
            <SettingRow label="Text size">
              <Segmented
                label="Text size"
                value={settings.textSize}
                options={[
                  { value: "small", label: "Small" },
                  { value: "normal", label: "Normal" },
                  { value: "large", label: "Large" },
                ]}
                onChange={(textSize) => onChange({ textSize })}
              />
            </SettingRow>
            <SettingRow label="Spacing">
              <Segmented
                label="Spacing"
                value={settings.spacing}
                options={[
                  { value: "comfortable", label: "Comfortable" },
                  { value: "compact", label: "Compact" },
                ]}
                onChange={(spacing) => onChange({ spacing })}
              />
            </SettingRow>
            <SettingRow label="Motion" hint="Slides and fades.">
              <Segmented
                label="Motion"
                value={settings.reduceMotion ? "reduced" : "system"}
                options={[
                  { value: "system", label: "Follow system" },
                  { value: "reduced", label: "Reduced" },
                ]}
                onChange={(motion) => onChange({ reduceMotion: motion === "reduced" })}
              />
            </SettingRow>
            <h3 className="set-group">Canvas</h3>
            <Switch
              label="Dot grid behind the canvas"
              checked={settings.canvasGrid}
              onChange={(canvasGrid) => onChange({ canvasGrid })}
            />
            <Switch
              label="Model and connector cards under steps"
              hint="Shows what each step uses, and whether it is ready."
              checked={settings.toolCards}
              onChange={(toolCards) => onChange({ toolCards })}
            />
          </SectionCard>

          <SectionCard
            {...part("defaults")}
            about="Where steps work, and what a new step starts with."
            icon={icon(SlidersHorizontalDuo)}
            tone="lime"
          >
            <SettingRow label="Working folder" hint="Steps read and write files here." stacked>
              <div className="row">
                <span className="mono selectable grow">{folder}</span>
                <button type="button" className="btn btn-small" onClick={onPickFolder}>
                  Change folder
                </button>
              </div>
            </SettingRow>
            <SettingRow
              label="Model for new steps"
              hint="Haiku is the cheapest of Claude's. Models of other providers work too, or search for one. A step can have its own."
            >
              <ModelPicker
                label="Model for new steps"
                unset={null}
                value={settings.defaultModel ?? "sonnet"}
                onChange={(defaultModel) => onChange({ defaultModel })}
              />
            </SettingRow>
            <SettingRow
              label="Model for searching skills"
              hint="Searches, reads and judges the skills and programs found on GitHub. Left to Noon, it takes a free or cheap model you connected, and moves to the next one if that one does not answer."
            >
              <ModelPicker
                label="Model for searching skills"
                unset={AUTOMATIC_READER}
                value={settings.readingModel ?? ""}
                onChange={(readingModel) => onChange({ readingModel: readingModel || null })}
              />
            </SettingRow>
            <SettingRow
              label="Which models steps may use"
              hint="When a plan or the chat picks a model for a step, it looks through the models you connected, such as OpenRouter's, for the best one that fits the job. Free models cost nothing but are slower and often cannot use tools. Paid ones are more reliable. This computer uses only Ollama or LM Studio, so flows work without internet."
            >
              <Segmented
                label="Which models steps may use"
                value={settings.modelCost}
                options={COSTS}
                onChange={(modelCost) => onChange({ modelCost })}
              />
            </SettingRow>
            <Switch
              label="Weigh big jobs with several models"
              hint="For a job with many parts, a few of your models check what was found side by side, then one draws the flow for you to approve. It costs about 6 to 8 model calls each time."
              checked={settings.council}
              onChange={(council) => onChange({ council })}
            />
            {settings.council && (
              <SettingRow label="How many weigh it" hint="More give more views, and cost more.">
                <Segmented
                  label="How many weigh it"
                  value={String(settings.councilHelpers)}
                  options={["2", "3", "4"].map((count) => ({ value: count, label: count }))}
                  onChange={(count) => onChange({ councilHelpers: Number(count) })}
                />
              </SettingRow>
            )}
          </SectionCard>

          <SectionCard
            {...part("notifications")}
            about="How you hear that a flow or a chat has ended, or needs you."
            icon={icon(BellDuo)}
            tone="amber"
          >
            <Switch
              label="Tell me when something ends or needs me"
              hint="A message in the window, and one on the screen when Noon is in the background."
              checked={settings.notifyWhenDone}
              onChange={(notifyWhenDone) => onChange({ notifyWhenDone })}
            />
          </SectionCard>

          <SectionCard
            {...part("providers")}
            about="Claude Code, Gemini, Codex, models on this computer, or your own key. Pick one to set it up."
            icon={icon(Cpu)}
            tone="rose"
          >
            <Providers
              claude={{ status: claudeState ?? null, onPress: () => onCheckClaude?.(), details: <>
                {claude}
                <TokenSaver on={settings.tokenSaver} onChange={(tokenSaver) => onChange({ tokenSaver })} />
              </> }}
              settings={settings}
              onChange={onChange}
              onStatuses={(found) => {
                setAdded(found.flatMap((one) => (isService(one.id) ? [one.id] : [])).join());
                onProviders?.(found);
              }}
            />
          </SectionCard>

          <SectionCard
            {...part("web")}
            about="A browser of Noon’s own. With it any model can read web pages, and shows where each fact came from."
            icon={icon(GlobeDuo)}
            tone="lime"
          >
            <WebAndApps control={settings} onControl={onChange} />
          </SectionCard>

          <SectionCard
            {...part("accounts")}
            about="More than one account for Claude, or for any company you use by key. Carry on with another at a limit."
            icon={icon(Users)}
            tone="amber"
          >
            <h3 className="set-group">Claude Code</h3>
            <Accounts />
            <h3 className="set-group">Other companies</h3>
            {/* Read again when a service is added or removed. */}
            <ProviderAccountsPanel key={added} />
            <Switch
              label="Move to another model by itself"
              hint="When a model reaches its limit, cannot be reached, or cannot read that much, another that costs nothing more takes over. Off, you are asked first."
              checked={settings.switchModels}
              onChange={(switchModels) => onChange({ switchModels })}
            />
            <SettingRow
              label="Waiting for a limit"
              hint="A run nobody watches, like a schedule, waits this long, then stops and keeps its work."
            >
              <select
                className="field"
                aria-label="How long an unattended run waits for a limit"
                value={settings.unattendedWaitMinutes}
                onChange={(e) => onChange({ unattendedWaitMinutes: Number(e.target.value) })}
              >
                {WAIT_CHOICES.map((choice) => (
                  <option key={choice.minutes} value={choice.minutes}>
                    {choice.label}
                  </option>
                ))}
              </select>
            </SettingRow>
          </SectionCard>

          <SectionCard
            {...part("spending")}
            about="Stop a flow before it costs more than you meant."
            icon={icon(ShieldCheckDuo)}
            tone="rose"
          >
            <SpentSoFar />
            <SettingRow
              label="Spending limit for new flows"
              hint="Dollars. A run stops and asks you at this amount. Empty means no limit."
            >
              <NumberField
                label="Spending limit for new flows, in dollars"
                value={settings.newFlowBudgetUsd ?? undefined}
                min={0.01}
                step={0.25}
                optional
                onChange={(limit) => onChange({ newFlowBudgetUsd: limit ?? null })}
              />
            </SettingRow>
            <SettingRow
              label="Most to spend in a day"
              hint="Dollars. Once reached, a new run asks first. Empty means no limit."
            >
              <NumberField
                label="Most to spend in a day, in dollars"
                value={settings.dailyLimitUsd ?? undefined}
                min={0.01}
                step={0.25}
                optional
                onChange={(limit) => onChange({ dailyLimitUsd: limit ?? null })}
              />
            </SettingRow>
            <SettingRow
              label="Most to spend in a month"
              hint="Dollars, counted from the 1st. Empty means no limit."
            >
              <NumberField
                label="Most to spend in a month, in dollars"
                value={settings.monthlyLimitUsd ?? undefined}
                min={0.01}
                step={0.25}
                optional
                onChange={(limit) => onChange({ monthlyLimitUsd: limit ?? null })}
              />
            </SettingRow>
          </SectionCard>

          <SectionCard
            {...part("github")}
            about="Only for publishing a flow as a link. Skills and programs are found without it."
            icon={<GithubMark size={18} />}
            tone="lime"
          >
            <GithubConnect />
          </SectionCard>

          <SectionCard
            {...part("advanced")}
            about="The technical side, and the files Noon keeps on this computer."
            icon={icon(DatabaseDuo)}
            tone="amber"
          >
            <Switch
              label="Developer mode"
              hint="Shows the technical settings of a flow. Safety facts always show."
              checked={settings.developerMode}
              onChange={(developerMode) => onChange({ developerMode })}
            />
            <SettingRow label="Data folder" hint="Where Noon keeps its files. They stay on this computer.">
              <button type="button" className="btn btn-small" onClick={() => api.openDataFolder().catch(say)}>
                Open data folder
              </button>
            </SettingRow>
            <h3 className="set-group">Start again</h3>
            <SettingRow label="Run history" hint="What past runs answered and cost.">
              <button type="button" className="btn btn-small btn-danger" onClick={() => setAsking("history")}>
                Clear run history
              </button>
            </SettingRow>
            <SettingRow label="Settings" hint="Your flows, skills, saved keys and runs stay.">
              <button type="button" className="btn btn-small btn-danger" onClick={() => setAsking("reset")}>
                Reset settings
              </button>
            </SettingRow>
            <h3 className="set-group">About Noon</h3>
            <div>
              <p className="selectable">Noon {version}. Open source under the MIT licence.</p>
              <p className="hint selectable">
                Icons: Solar by 480 Design, CC BY 4.0 (creativecommons.org/licenses/by/4.0), adapted. Brand logos
                belong to their owners. Noon is not made by Anthropic.
              </p>
            </div>
          </SectionCard>
        </div>
      </div>

      {asking && (
        <Dialog
          title={asking === "history" ? "Clear the run history?" : "Reset all settings?"}
          icon={asking === "history" ? Trash2 : Undo2}
          tone="danger"
          about={
            asking === "history"
              ? "What past runs answered and cost will be gone. This cannot be undone."
              : "Everything on this page goes back to how it came: appearance, working folder, models, spending limits, services you added and where your programs are. Your flows, skills, saved keys, accounts and run history stay."
          }
          onClose={() => setAsking(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setAsking(null)}>
                Cancel
              </button>
              <button type="button" className="btn btn-danger" onClick={confirm}>
                {asking === "history" ? "Clear history" : "Reset settings"}
              </button>
            </>
          }
        />
      )}
    </main>
  );
}
