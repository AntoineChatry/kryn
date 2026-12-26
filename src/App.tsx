import { useEffect, useState } from "react";
import { AppShell } from "@/components/layout/AppShell";
import { isLanguage, setLanguage, systemLanguage, t } from "@/i18n";
import { startWelcome } from "@/features/welcome/first-steps";
import { useArrangement } from "@/lib/arrangement";
import { errorMessage, ipc } from "@/lib/ipc";
import { notifyFor, notifyLoop, notifySchedule, notifyWoken } from "@/lib/notify";
import { KEYS, settings } from "@/lib/settings";
import { applyTheme, isThemeChoice } from "@/lib/theme";
import { useAgents } from "@/stores/agents";
import { useCosts } from "@/stores/costs";
import { useShortcutKeys } from "@/lib/shortcuts";
import { useLoops } from "@/stores/loops";
import { useMcp } from "@/stores/mcp";
import { useDuels } from "@/stores/duels";
import { usePlans } from "@/stores/plans";
import { usePreview } from "@/stores/preview";
import { useProjects } from "@/stores/projects";
import { listen } from "@tauri-apps/api/event";
import type { AutoBackup, CheckLoop, ScheduleEvent, SessionEvent } from "@/lib/ipc";
import { RUNTIME_REFRESH_MS, useProviders } from "@/stores/providers";
import { useSchedules } from "@/stores/schedules";
import { useSessions } from "@/stores/sessions";
import { useTerminals } from "@/stores/terminals";
import { loadUnsent } from "@/stores/unsent";
import { watchUpdates } from "@/stores/updates";
import { useUi, type Density } from "@/stores/ui";

/** How often the sessions put to sleep are checked. */
const WAKE_CHECK_MS = 30_000;

/** Loads backend status and persisted UI settings before rendering the shell. */
export default function App() {
  const [ready, setReady] = useState(false);
  const [fatal, setFatal] = useState<string | null>(null);
  const density = useUi((s) => s.density);
  const theme = useUi((s) => s.theme);
  const language = useUi((s) => s.language);

  useEffect(() => {
    setLanguage(systemLanguage());
    (async () => {
      // After a reload of the interface, the terminals and the texts it had are lost.
      await ipc.terminalCloseAll();
      await ipc.filesUnsaved(false);
      await ipc.previewClose();
      const status = await ipc.appStatus();
      useUi.getState().setStatus(status);
      // Without storage there are no settings to load: start with defaults,
      // the top bar shows the storage error.
      if (!status.storageError) {
        await settings.load("ui.");
        await settings.load("models.");
        const language = settings.get<unknown>(KEYS.language, null);
        if (isLanguage(language)) {
          setLanguage(language);
          useUi.getState().setLanguage(language);
        }
        useUi.getState().setDensity(settings.get<Density>(KEYS.density, "compact"));
        const theme = settings.get<unknown>(KEYS.theme, null);
        useUi.getState().setTheme(isThemeChoice(theme) ? theme : "system");
        useCosts.getState().load();
        usePreview.getState().load();
        useShortcutKeys.getState().load();
        useArrangement.getState().load();
        useTerminals.setState({ open: settings.get(KEYS.terminalOpen, true) });
        await loadUnsent().catch((e) => useUi.getState().setUnsentError(errorMessage(e)));
        await useProjects.getState().load();
        useTerminals.getState().restore();
        await useProviders.getState().load();
        startWelcome(useProviders.getState().providers.length, useProjects.getState().projects.length);
        if (!useUi.getState().welcome) useUi.getState().setView(useArrangement.getState().start);
        await useAgents.getState().load();
        await useMcp.getState().load();
        await useSchedules.getState().refresh();
        await ipc.backupAuto().catch((e) => ({ on: false, folder: "", chosen: false, last: null, error: errorMessage(e) })).then(useUi.getState().setAutoBackup);
      }
      void useTerminals.getState().loadShells();
      // Without storage, or a failure before the theme was read.
      if (useUi.getState().theme === null) useUi.getState().setTheme("system");
      setReady(true);
    })().catch((e) => {
      if (useUi.getState().theme === null) useUi.getState().setTheme("system");
      setFatal(errorMessage(e));
    });
  }, []);

  // Runtime state of the providers (sidebar), refreshed periodically once started.
  // Streamed answers and session state changes from the backend.
  useEffect(() => {
    const off = listen<SessionEvent>("kryn://session", (e) => {
      useSessions.getState().apply(e.payload);
      // A summary is not an answer.
      if (!useSessions.getState().compacting.has(e.payload.sessionId)) notifyFor(e.payload);
      // A turn may load or swap a model: refresh the runtime panel when it ends.
      if (e.payload.type === "status" && e.payload.status !== "running") void useProviders.getState().refreshRuntime();
      // It may be the session of a plan.
      if (e.payload.type === "status") void usePlans.getState().refresh();
    });
    const offPlans = listen("kryn://plan", () => void usePlans.getState().refresh());
    const offDuels = listen("kryn://duel", () => void useDuels.getState().refresh());
    const offLoops = listen<CheckLoop>("kryn://loop", (e) => {
      useLoops.getState().apply(e.payload);
      notifyLoop(e.payload);
    });
    void useLoops.getState().load().catch(() => {});
    const offSchedules = listen<ScheduleEvent>("kryn://schedule", (e) => {
      notifySchedule(e.payload);
      void useSchedules.getState().refresh();
    });
    const offBackup = listen<AutoBackup>("kryn://backup", (e) => useUi.getState().setAutoBackup(e.payload));
    const offMcp = listen("kryn://mcp", () => void useMcp.getState().load());
    return () => {
      void off.then((f) => f());
      void offPlans.then((f) => f());
      void offDuels.then((f) => f());
      void offLoops.then((f) => f());
      void offMcp.then((f) => f());
      void offBackup.then((f) => f());
      void offSchedules.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (!ready) return;
    const t = window.setInterval(() => void useProviders.getState().refreshRuntime(), RUNTIME_REFRESH_MS);
    return () => window.clearInterval(t);
  }, [ready]);

  useEffect(() => (ready ? watchUpdates() : undefined), [ready]);

  // Sessions put to sleep come back at their time, or at startup if it passed meanwhile.
  useEffect(() => {
    if (!ready) return;
    const wake = () => void useSessions.getState().wakeDue().then(notifyWoken, () => {});
    wake();
    const t = window.setInterval(wake, WAKE_CHECK_MS);
    return () => window.clearInterval(t);
  }, [ready]);

  useEffect(() => {
    document.documentElement.dataset.density = density;
  }, [density]);

  useEffect(() => {
    if (theme) applyTheme(theme);
  }, [theme]);

  if (fatal) {
    return (
      <div className="flex h-full items-center justify-center p-6 font-mono text-xs text-destructive">
        {t("app.startupError", { error: fatal })}
      </div>
    );
  }
  // Texts are read when a component renders: another language starts the screens again.
  return ready ? <AppShell key={language} /> : null;
}
