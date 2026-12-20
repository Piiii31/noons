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
import { SearchKey } from "../ui/SearchKey";
import { NumberField } from "../ui/fields";
import { AUTOMATIC_READER, ModelPicker } from "../ui/pickers";
import { GithubConnect } from "../ui/GithubConnect";
import { GithubMark } from "../ui/GithubMark";
import {
  Bell,
  BellDuo,
  Code,
  CodeDuo,
  Cpu,
  Database,
  DatabaseDuo,
  Info,
  InfoDuo,
  Palette,
  PaletteDuo,
  ShieldCheck,
  ShieldCheckDuo,
  SlidersHorizontal,
  SlidersHorizontalDuo,
  Sparkle,
  SparkleDuo,
  Users,
  type IconType,
} from "../ui/icons";
import { Switch } from "../ui/kit/controls";
import { Segmented } from "../ui/kit/Segmented";
import { SectionCard, SettingRow } from "../ui/kit/SectionCard";
import { showToast } from "../ui/kit/toasts";
import { activeSection, SECTIONS } from "../ui/settingsNav";
import { SpentSoFar } from "../ui/SpentSoFar";
import { ThemePicker } from "../ui/ThemePicker";
import { TokenSaver } from "../ui/TokenSaver";

interface Props {
  settings: Chosen;
  /** Where steps work, chosen or not. */
  folder: string;
  /** Answers, when it can, once the change is on disk. */
  onChange: (patch: Partial<Chosen>) => Promise<unknown> | void;
  onPickFolder: () => void;
  /** What the app says about Claude Code. */
  claude: ReactNode;
  onChooseClaude: () => void;
  /** Told what each provider is like once a key is saved or a program signed in. */
  onProviders: (found: ProviderStatus[]) => void;
  /** A section to scroll to when the page opens, such as one a button elsewhere pointed at. */
  at?: string;
  /** Said once the page has gone there, so the next visit starts at the top. */
  onArrived?: () => void;
}

const say = (error: unknown) => showToast({ kind: "error", text: String(error) });

/** Reading skills is simple work, so the cheapest model does it unless told otherwise. */
const NAV_ICONS: Record<(typeof SECTIONS)[number]["id"], ReactNode> = {
  appearance: <Palette size={16} aria-hidden="true" />,
  defaults: <SlidersHorizontal size={16} aria-hidden="true" />,
  notifications: <Bell size={16} aria-hidden="true" />,
  claude: <Sparkle size={16} aria-hidden="true" />,
  providers: <Cpu size={16} aria-hidden="true" />,
  accounts: <Users size={16} aria-hidden="true" />,
  spending: <ShieldCheck size={16} aria-hidden="true" />,
  github: <GithubMark size={15} />,
  developer: <Code size={16} aria-hidden="true" />,
  data: <Database size={16} aria-hidden="true" />,
  about: <Info size={16} aria-hidden="true" />,
};

const icon = (Icon: IconType) => <Icon size={19} aria-hidden="true" />;

export function Settings({ settings, folder, onChange, onPickFolder, claude, onChooseClaude, onProviders, at, onArrived }: Props) {
  const [version, setVersion] = useState("");
  const [asking, setAsking] = useState<"history" | "reset" | null>(null);
  // The added services as the app has them: the key list is read again when they change.
  const [added, setAdded] = useState("");
  const [active, setActive] = useState<string>(SECTIONS[0].id);
  const page = useRef<HTMLElement>(null);
  /** A section chosen from the list stays pointed at until the person scrolls on their own. */
  const pinned = useRef<string | null>(null);

  useEffect(() => {
    getVersion().then(setVersion, say);
  }, []);

  // The list at the side points at the section being read.
  useEffect(() => {
    const scroller = page.current;
    if (!scroller) return;
    const look = () => {
      if (pinned.current) return setActive(pinned.current);
      const base = scroller.getBoundingClientRect().top;
      const tops = SECTIONS.map(({ id }) => ({
        id,
        top: (document.getElementById(id)?.getBoundingClientRect().top ?? 0) - base,
      }));
      const atEnd = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 4;
      setActive(activeSection(tops, atEnd && scroller.scrollTop > 0));
    };
    const free = () => {
      pinned.current = null;
    };
    look();
    scroller.addEventListener("scroll", look, { passive: true });
    for (const own of ["wheel", "touchstart", "pointerdown", "keydown"]) scroller.addEventListener(own, free, { passive: true });
    window.addEventListener("resize", look);
    return () => {
      scroller.removeEventListener("scroll", look);
      for (const own of ["wheel", "touchstart", "pointerdown", "keydown"]) scroller.removeEventListener(own, free);
      window.removeEventListener("resize", look);
    };
  }, []);

  const jump = (id: string) => {
    pinned.current = id;
    document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" });
    setActive(id);
  };

  // Opened from a button that points at one section, such as "Add other models".
  useEffect(() => {
    if (!at) return;
    jump(at);
    onArrived?.();
  }, [at]);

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
      <header className="set-top">
        <h1 className="screen-title">Settings</h1>
        <p className="page-lead">Make Noon yours. Every change is saved as you make it.</p>
      </header>

      <div className="set-layout">
        <nav className="set-nav" aria-label="Settings sections">
          <ul>
            {SECTIONS.map(({ id, name }) => (
              <li key={id}>
                <a
                  href={`#${id}`}
                  aria-current={active === id ? "true" : undefined}
                  onClick={(event) => {
                    event.preventDefault();
                    jump(id);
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
          <SectionCard id="appearance" title="Appearance" about="How Noon looks and moves." icon={icon(PaletteDuo)} tone="rose">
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
            <Switch
              label="Dot grid behind the canvas"
              checked={settings.canvasGrid}
              onChange={(canvasGrid) => onChange({ canvasGrid })}
            />
          </SectionCard>

          <SectionCard
            id="defaults"
            title="Folders and defaults"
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
          </SectionCard>

          <SectionCard
            id="notifications"
            title="Run notifications"
            about="How you hear that a run has ended."
            icon={icon(BellDuo)}
            tone="amber"
          >
            <Switch
              label="Tell me when a run ends"
              hint="A message in the window, and a system one when Noon is in the background."
              checked={settings.notifyWhenDone}
              onChange={(notifyWhenDone) => onChange({ notifyWhenDone })}
            />
          </SectionCard>

          <SectionCard
            id="claude"
            title="Claude Code"
            about="The program that does the work in every step."
            icon={icon(SparkleDuo)}
            tone="lime"
          >
            {claude}
            <SettingRow label="Where is claude?" stacked>
              <div className="row">
                <span className="mono selectable grow">{settings.claudePath ?? "Found automatically"}</span>
                <button type="button" className="btn btn-small" onClick={onChooseClaude}>
                  Choose file
                </button>
                {settings.claudePath && (
                  <button type="button" className="btn btn-small" onClick={() => onChange({ claudePath: null })}>
                    Find automatically
                  </button>
                )}
              </div>
            </SettingRow>
            <TokenSaver on={settings.tokenSaver} onChange={(tokenSaver) => onChange({ tokenSaver })} />
          </SectionCard>

          <SectionCard
            id="providers"
            title="Other models"
            about="Gemini, Codex, models on this computer, or your own key. Pick one to set it up."
            icon={icon(Cpu)}
            tone="rose"
          >
            <Providers
              settings={settings}
              onChange={onChange}
              onStatuses={(found) => {
                setAdded(found.flatMap((one) => (isService(one.id) ? [one.id] : [])).join());
                onProviders?.(found);
              }}
            />
            <SearchKey />
          </SectionCard>

          <SectionCard
            id="accounts"
            title="Accounts"
            about="More than one account for Claude, or for any company you use by key. Carry on with another at a limit."
            icon={icon(Users)}
            tone="amber"
          >
            <h3 className="accounts-title">Claude Code</h3>
            <Accounts />
            <h3 className="accounts-title">Other companies</h3>
            {/* Read again when a service is added or removed. */}
            <ProviderAccountsPanel key={added} />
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
            id="spending"
            title="Spending"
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
            id="github"
            title="GitHub"
            about="Only for publishing a flow as a link. Skills and programs are found without it."
            icon={<GithubMark size={18} />}
            tone="lime"
          >
            <GithubConnect />
          </SectionCard>

          <SectionCard
            id="developer"
            title="Developer"
            about="The technical side of a flow."
            icon={icon(CodeDuo)}
            tone="rose"
          >
            <Switch
              label="Developer mode"
              hint="Shows the technical settings of a flow. Safety facts always show."
              checked={settings.developerMode}
              onChange={(developerMode) => onChange({ developerMode })}
            />
          </SectionCard>

          <SectionCard
            id="data"
            title="Data"
            about="Kept on this computer only."
            icon={icon(DatabaseDuo)}
            tone="amber"
          >
            <SettingRow label="Data folder" hint="Where Noon keeps its files.">
              <button type="button" className="btn btn-small" onClick={() => api.openDataFolder().catch(say)}>
                Open data folder
              </button>
            </SettingRow>
            <SettingRow label="Run history" hint="What past runs answered and cost.">
              <button type="button" className="btn btn-small btn-danger" onClick={() => setAsking("history")}>
                Clear run history
              </button>
            </SettingRow>
            <SettingRow label="Settings" hint="Your flows, skills and runs stay.">
              <button type="button" className="btn btn-small btn-danger" onClick={() => setAsking("reset")}>
                Reset settings
              </button>
            </SettingRow>
          </SectionCard>

          <SectionCard id="about" title="About" about="What this is." icon={icon(InfoDuo)} tone="lime">
            <p className="selectable">Noon {version}. Open source under the MIT licence.</p>
            <p className="hint selectable">
              Icons: Solar by 480 Design, CC BY 4.0 (creativecommons.org/licenses/by/4.0), adapted. Brand logos belong
              to their owners. Noon is not made by Anthropic.
            </p>
          </SectionCard>
        </div>
      </div>

      {asking && (
        <Dialog
          title={asking === "history" ? "Clear the run history?" : "Reset all settings?"}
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
        >
          <p>
            {asking === "history"
              ? "What past runs answered and cost will be gone. This cannot be undone."
              : "Appearance, basics and developer mode go back to how they came. Your flows, skills and run history stay."}
          </p>
        </Dialog>
      )}
    </main>
  );
}
