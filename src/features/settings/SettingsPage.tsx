import { Bot, Database, Keyboard, MonitorCog, type LucideIcon } from "lucide-react";
import { useState, type ReactNode } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Switch } from "@/components/ui/switch";
import { Button } from "@/components/ui/button";
import { LANGUAGES, isLanguage, setLanguage, systemLanguage, t } from "@/i18n";
import { KEYS, settings } from "@/lib/settings";
import { describeShortcut, SHORTCUTS } from "@/lib/shortcuts";
import { THEMES, type ThemeChoice } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useTerminals } from "@/stores/terminals";
import { useUi, type Density } from "@/stores/ui";
import { CostSection } from "./CostSection";
import { SmallModelSection } from "./SmallModelSection";
import { VaultSection } from "./VaultSection";

const DENSITIES: Density[] = ["compact", "comfortable"];
/** `MAX_ROUNDS` of the Rust side. */
const DEFAULT_ROUNDS = 25;
const ROUNDS = [DEFAULT_ROUNDS, 50, 100, 200];

function Section({
  icon,
  title,
  children,
}: {
  icon: LucideIcon;
  title: string;
  children: ReactNode;
}) {
  return (
    <SectionCard icon={icon} title={title}>
      <div className="flex flex-col gap-3 px-3 py-3">{children}</div>
    </SectionCard>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-4">
      <span className="w-[200px] shrink-0 text-muted-foreground">{label}</span>
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

export function SettingsPage() {
  const { density, setDensity, theme, setTheme, bumpLayout, status, language } = useUi();
  const [maxRounds, setMaxRounds] = useState(() => settings.get(KEYS.maxRounds, DEFAULT_ROUNDS));
  const [notifications, setNotifications] = useState(() => settings.get(KEYS.notifications, true));

  const changeLanguage = (value: string) => {
    const l = isLanguage(value) ? value : null;
    setLanguage(l ?? systemLanguage());
    useUi.getState().setLanguage(l);
    if (l) settings.set(KEYS.language, l);
    else void settings.remove(KEYS.language);
  };

  const changeTheme = (choice: ThemeChoice) => {
    setTheme(choice);
    if (choice === "system") void settings.remove(KEYS.theme);
    else settings.set(KEYS.theme, choice);
  };

  const changeDensity = (d: Density) => {
    setDensity(d);
    settings.set(KEYS.density, d);
  };

  const changeMaxRounds = (n: number) => {
    setMaxRounds(n);
    if (n === DEFAULT_ROUNDS) void settings.remove(KEYS.maxRounds);
    else settings.set(KEYS.maxRounds, n);
  };

  const resetLayout = async () => {
    await settings.remove(KEYS.mainLayout);
    await settings.remove(KEYS.sidebarWidth);
    await settings.remove(KEYS.workspaceLayout);
    await settings.remove(KEYS.terminalOpen);
    await settings.remove(KEYS.terminalHeight);
    useTerminals.setState({ open: true });
    bumpLayout();
  };

  return (
    <div className="flex max-w-3xl flex-col gap-4 p-4">
      <Section icon={MonitorCog} title={t("settings.interface")}>
        <Row label={t("settings.language")}>
          <select
            name="language"
            value={language ?? ""}
            onChange={(e) => changeLanguage(e.target.value)}
            className="h-7 rounded-md border border-input bg-input/30 px-2 text-xs outline-none focus-visible:border-ring"
          >
            <option value="">{t("settings.systemLanguage", { name: LANGUAGES[systemLanguage()].name })}</option>
            {Object.entries(LANGUAGES).map(([code, l]) => (
              <option key={code} value={code}>
                {l.name}
              </option>
            ))}
          </select>
        </Row>
        <Row label={t("settings.theme")}>
          <div className="inline-flex rounded-md border border-border p-0.5">
            {THEMES.map((x) => (
              <button
                key={x}
                type="button"
                onClick={() => changeTheme(x)}
                className={cn(
                  "rounded-sm px-3 py-1 text-xs",
                  theme === x ? "bg-accent text-foreground" : "text-muted-foreground hover:text-foreground",
                )}
              >
                {t(`settings.themes.${x}`)}
              </button>
            ))}
          </div>
        </Row>
        <Row label={t("settings.density")}>
          <div className="inline-flex rounded-md border border-border p-0.5">
            {DENSITIES.map((d) => (
              <button
                key={d}
                type="button"
                onClick={() => changeDensity(d)}
                className={cn(
                  "rounded-sm px-3 py-1 text-xs",
                  density === d
                    ? "bg-accent text-foreground"
                    : "text-muted-foreground hover:text-foreground",
                )}
              >
                {t(`settings.${d}`)}
              </button>
            ))}
          </div>
        </Row>
        <Row label={t("settings.notifications")}>
          <div className="flex items-center gap-3">
            <Switch
              checked={notifications}
              label={t("settings.notifications")}
              onChange={(on) => {
                setNotifications(on);
                if (on) void settings.remove(KEYS.notifications);
                else settings.set(KEYS.notifications, false);
              }}
            />
            <span className="text-xs text-muted-foreground">{t("settings.notificationsHint")}</span>
          </div>
        </Row>
        <Row label={t("settings.panelLayout")}>
          <Button variant="outline" size="sm" onClick={resetLayout}>
            {t("settings.reset")}
          </Button>
        </Row>
      </Section>

      <Section icon={Bot} title={t("settings.agents")}>
        <Row label={t("settings.maxRounds")}>
          <select
            name="max-rounds"
            value={maxRounds}
            onChange={(e) => changeMaxRounds(Number(e.target.value))}
            className="h-7 rounded-md border border-input bg-input/30 px-2 text-xs outline-none focus-visible:border-ring"
          >
            {ROUNDS.map((n) => (
              <option key={n} value={n}>
                {n === DEFAULT_ROUNDS ? t("settings.defaultRounds", { count: n }) : n}
              </option>
            ))}
          </select>
        </Row>
        <p className="text-xs text-muted-foreground">{t("settings.maxRoundsHint")}</p>
      </Section>

      <SmallModelSection />

      <CostSection />

      <VaultSection />

      <Section icon={Keyboard} title={t("settings.shortcuts")}>
        <table className="w-full text-left">
          <tbody>
            {SHORTCUTS.map((s) => (
              <tr key={s.keys}>
                <td className="w-[200px] py-0.5">
                  <kbd className="rounded border border-border bg-muted px-1.5 py-0.5 font-mono text-[11px]">
                    {s.keys}
                  </kbd>
                </td>
                <td className="py-0.5 text-muted-foreground">{describeShortcut(s.action)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </Section>

      <Section icon={Database} title={t("settings.data")}>
        <Row label={t("settings.dataFolder")}>
          <code className="font-mono text-xs select-text">{status?.dataDir}</code>
        </Row>
        <Row label={t("settings.version")}>
          <code className="font-mono text-xs">{status?.version}</code>
        </Row>
      </Section>
    </div>
  );
}
