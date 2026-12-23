import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Group, Panel, Separator, usePanelRef, type Layout } from "react-resizable-panels";
import { DashboardPage } from "@/features/dashboard/DashboardPage";
import { FilesPage } from "@/features/files/FilesPage";
import { UnsavedDialog } from "@/features/files/UnsavedDialog";
import { GitPage } from "@/features/git/GitPage";
import { PreviewPanel } from "@/features/preview/PreviewPanel";
import { ProjectsPage } from "@/features/projects/ProjectsPage";
import { AgentsPage } from "@/features/agents/AgentsPage";
import { LogsPage } from "@/features/logs/LogsPage";
import { McpPage } from "@/features/mcp/McpPage";
import { MonitoringPage } from "@/features/monitoring/MonitoringPage";
import { PlansPage } from "@/features/plans/PlansPage";
import { ProvidersPage } from "@/features/providers/ProvidersPage";
import { SchedulesPage } from "@/features/schedules/SchedulesPage";
import { SkillsPage } from "@/features/skills/SkillsPage";
import { SearchDialog, useSearch } from "@/features/sessions/SearchDialog";
import { SessionsPage } from "@/features/sessions/SessionsPage";
import { RestoredDialog } from "@/features/settings/RestoredDialog";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { UpdateDialog } from "@/features/updates/UpdateDialog";
import { Welcome } from "@/features/welcome/Welcome";
import { BottomPanel, useAgentSession, usePanelShown } from "@/features/terminal/BottomPanel";
import { PREVIEW_MIN, TERMINAL_MIN, terminalFits, useArrangement } from "@/lib/arrangement";
import { KEYS, settings } from "@/lib/settings";
import { useShortcuts, type ShortcutAction } from "@/lib/shortcuts";
import { usePreview } from "@/stores/preview";
import { useTerminals } from "@/stores/terminals";
import { useUi } from "@/stores/ui";
import { Sidebar } from "./Sidebar";
import { TopBar } from "./TopBar";

/** Sidebar sizes in pixels. */
const SIDEBAR = { default: 240, min: 180, max: 360, collapsed: 48 };

/** Whether the terminal goes beside the page, in this width: alone, or with the web preview. */
const roomFor = (width: number) => ({ alone: terminalFits(width, false), withPreview: terminalFits(width, true) });

export function AppShell() {
  const { view, welcome, setView, setSidebarCollapsed, layoutEpoch } = useUi();
  const sidebarRef = usePanelRef();

  const toggleSidebar = useCallback(() => {
    const p = sidebarRef.current;
    if (!p) return;
    if (p.isCollapsed()) {
      // The library only remembers the pre-collapse size in memory; after a restart we
      // restore the last expanded width ourselves. Read it before expand() overwrites it.
      const width = settings.get<number>(KEYS.sidebarWidth, SIDEBAR.default);
      p.expand();
      p.resize(width);
    } else {
      p.collapse();
    }
  }, [sidebarRef]);

  const panelShown = usePanelShown();
  const agentSession = useAgentSession();
  const previewOpen = usePreview((s) => s.open);
  const togglePanel = useCallback(() => {
    const { tabs, add, setOpen } = useTerminals.getState();
    if (!panelShown && tabs.length === 0 && agentSession === null) add();
    else setOpen(!panelShown);
  }, [panelShown, agentSession]);

  const onShortcut = useCallback(
    (a: ShortcutAction) => {
      if (a.type === "toggleSidebar") toggleSidebar();
      else if (a.type === "toggleTerminal") togglePanel();
      else if (a.type === "togglePreview") usePreview.getState().setOpen(!usePreview.getState().open);
      else if (a.type === "toggleInspector") {
        // Only where they can be seen.
        const { open, beside, narrow } = usePreview.getState();
        if (useUi.getState().view !== "sessions" || (narrow && (open || beside))) return;
        const { inspector, change } = useArrangement.getState();
        change({ inspector: !inspector });
      }
      else if (a.type === "search") useSearch.getState().setOpen(true);
      else setView(a.view);
    },
    [toggleSidebar, togglePanel, setView],
  );
  useShortcuts(onShortcut);

  const { menuSide, terminalSide, previewSide } = useArrangement();
  const [room, setRoom] = useState(() => roomFor(window.innerWidth - settings.get(KEYS.sidebarWidth, SIDEBAR.default)));
  const beside = panelShown && terminalSide === "right" && (previewOpen ? room.withPreview : room.alone);
  useEffect(() => usePreview.setState({ beside }), [beside]);
  // In another order, the library goes back to proportions kept from another width of the window.
  const sidebarWidth = useRef(0);
  useLayoutEffect(() => {
    const width = sidebarWidth.current;
    // Once the library has laid the panels out again, before the screen is drawn.
    if (width > 0) queueMicrotask(() => sidebarRef.current?.resize(width));
  }, [menuSide, sidebarRef]);

  const vertical = <Separator className="w-px bg-border transition-colors data-[separator]:hover:bg-primary/60" />;
  const sidebar = (
    <>
      {menuSide === "right" && vertical}
      <Panel
        id="sidebar"
        panelRef={sidebarRef}
        defaultSize={SIDEBAR.default}
        minSize={SIDEBAR.min}
        maxSize={SIDEBAR.max}
        collapsible
        collapsedSize={SIDEBAR.collapsed}
        groupResizeBehavior="preserve-pixel-size"
        onResize={(size) => {
          const collapsed = sidebarRef.current?.isCollapsed() ?? false;
          setSidebarCollapsed(collapsed);
          sidebarWidth.current = size.inPixels;
          if (!collapsed) settings.set(KEYS.sidebarWidth, Math.round(size.inPixels));
        }}
      >
        <Sidebar onToggle={toggleSidebar} />
      </Panel>
      {menuSide === "left" && vertical}
    </>
  );
  const preview = previewOpen && (
    <>
      {previewSide === "right" && vertical}
      <Panel
        id="preview"
        defaultSize={settings.get(KEYS.previewWidth, 480)}
        minSize={PREVIEW_MIN}
        groupResizeBehavior="preserve-pixel-size"
        onResize={(size) => settings.set(KEYS.previewWidth, Math.round(size.inPixels))}
      >
        <PreviewPanel />
      </Panel>
      {previewSide === "left" && vertical}
    </>
  );
  const terminal = (
    <>
      {beside ? vertical : <Separator className="h-px bg-border transition-colors data-[separator]:hover:bg-primary/60" />}
      <Panel
        id="terminal"
        defaultSize={beside ? settings.get(KEYS.terminalWidth, 420) : settings.get(KEYS.terminalHeight, 200)}
        minSize={beside ? TERMINAL_MIN : 90}
        groupResizeBehavior="preserve-pixel-size"
        onResize={(size) => settings.set(beside ? KEYS.terminalWidth : KEYS.terminalHeight, Math.round(size.inPixels))}
      >
        <BottomPanel />
      </Panel>
    </>
  );

  return (
    <Group
      key={layoutEpoch}
      id="main"
      className="h-full"
      defaultLayout={settings.get<Layout | undefined>(KEYS.mainLayout, undefined)}
      onLayoutChanged={(layout, meta) =>
        settings.set(KEYS.mainLayout, meta.requestedLayout ?? layout)
      }
    >
      {menuSide === "left" && sidebar}
      <Panel id="content" minSize={480} onResize={(size) => {
        const next = roomFor(size.inPixels);
        setRoom((r) => (r.alone === next.alone && r.withPreview === next.withPreview ? r : next));
      }}>
        <div className="flex h-full flex-col">
          <SearchDialog />
          <UpdateDialog />
          <RestoredDialog />
          <UnsavedDialog />
          <TopBar onToggleSidebar={toggleSidebar} panelShown={panelShown} onTogglePanel={togglePanel} />
          <Group id="content-rows" orientation="vertical" className="min-h-0 flex-1">
            <Panel id="page" minSize={240}>
              <Group id="page-columns" className="h-full">
                {previewSide === "left" && preview}
                <Panel id="view" minSize={380} onResize={(size) => usePreview.getState().setRoom(size.inPixels)}>
                  <main className="h-full overflow-auto">
                    {view === "dashboard" && (welcome ? <Welcome /> : <DashboardPage />)}
                    {view === "projects" && <ProjectsPage />}
                    {view === "sessions" && <SessionsPage />}
                    {view === "plans" && <PlansPage />}
                    {view === "schedules" && <SchedulesPage />}
                    {view === "files" && <FilesPage />}
                    {view === "git" && <GitPage />}
                    {view === "agents" && <AgentsPage />}
                    {view === "providers" && <ProvidersPage />}
                    {view === "mcp" && <McpPage />}
                    {view === "skills" && <SkillsPage />}
                    {view === "monitoring" && <MonitoringPage />}
                    {view === "logs" && <LogsPage />}
                    {view === "settings" && <SettingsPage />}
                  </main>
                </Panel>
                {previewSide === "right" && preview}
                {beside && terminal}
              </Group>
            </Panel>
            {panelShown && !beside && terminal}
          </Group>
        </div>
      </Panel>
      {menuSide === "right" && sidebar}
    </Group>
  );
}
