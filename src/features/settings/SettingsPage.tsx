import { Bot, MonitorCog, type LucideIcon } from "lucide-react";
import { useState, type ReactNode } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Switch } from "@/components/ui/switch";
import { Button } from "@/components/ui/button";
import { formatNumber, LANGUAGES, isLanguage, setLanguage, systemLanguage, t } from "@/i18n";
import { KEYS, settings } from "@/lib/settings";
import { DEFAULT_SUMMARY_AT, readSummaryAt, SUMMARY_SIZES, type SummaryAt } from "@/lib/summary";
import { THEMES, type ThemeChoice } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useTerminals } from "@/stores/terminals";
import { useUi, type Density } from "@/stores/ui";
import { ArrangementSection } from "./ArrangementSection";
import { CostSection } from "./CostSection";
import { DataSection } from "./DataSection";
import { ShortcutsSection } from "./ShortcutsSection";
import { SmallModelSection } from "./SmallModelSection";
import { UpdatesSection } from "./UpdatesSection";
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
      <span className="w-[12.5rem] shrink-0 text-muted-foreground">{label}</span>
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

export function SettingsPage() {
  const { density, setDensity, theme, setTheme, bumpLayout, language } = useUi();
  const [maxRounds, setMaxRounds] = useState(() => settings.get(KEYS.maxRounds, DEFAULT_ROUNDS));
  const [summaryAt, setSummaryAt] = useState(() => readSummaryAt(settings.get<unknown>(KEYS.summaryAt, null)));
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

  const changeSummaryAt = (value: string) => {
    const at: SummaryAt = value === "never" || value === "full" ? value : Number(value);
    setSummaryAt(at);
    if (at === DEFAULT_SUMMARY_AT) void settings.remove(KEYS.summaryAt);
    else settings.set(KEYS.summaryAt, at);
  };

  const resetLayout = async () => {
    await settings.remove(KEYS.mainLayout);
    await settings.remove(KEYS.sidebarWidth);
    await settings.remove(KEYS.workspaceLayout);
    await settings.remove(KEYS.sessionsWidth);
    await settings.remove(KEYS.inspectorWidth);
    await settings.remove(KEYS.terminalOpen);
    await settings.remove(KEYS.terminalHeight);
    await settings.remove(KEYS.terminalWidth);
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

      <ArrangementSection />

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
        <Row label={t("settings.summaryAt")}>
          <select
            name="summary-at"
            value={summaryAt}
            onChange={(e) => changeSummaryAt(e.target.value)}
            className="h-7 rounded-md border border-input bg-input/30 px-2 text-xs outline-none focus-visible:border-ring"
          >
            <option value="never">{t("settings.summaryNever")}</option>
            <option value="full">{t("settings.summaryFull")}</option>
            {SUMMARY_SIZES.map((n) => (
              <option key={n} value={n}>
                {t(n === DEFAULT_SUMMARY_AT ? "settings.summaryFromDefault" : "settings.summaryFrom", { n: formatNumber(n) })}
              </option>
            ))}
          </select>
        </Row>
        <p className="text-xs text-muted-foreground">{t("settings.summaryAtHint")}</p>
      </Section>

      <SmallModelSection />

      <CostSection />

      <VaultSection />

      <ShortcutsSection />

      <UpdatesSection />

      <DataSection />
    </div>
  );
}
