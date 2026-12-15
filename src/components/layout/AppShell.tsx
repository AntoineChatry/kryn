import { useCallback } from "react";
import { Group, Panel, Separator, usePanelRef, type Layout } from "react-resizable-panels";
import { DashboardPage } from "@/features/dashboard/DashboardPage";
import { ProjectsPage } from "@/features/projects/ProjectsPage";
import { ProvidersPage } from "@/features/providers/ProvidersPage";
import { SessionsPage } from "@/features/sessions/SessionsPage";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { KEYS, settings } from "@/lib/settings";
import { useShortcuts, type ShortcutAction } from "@/lib/shortcuts";
import { useUi } from "@/stores/ui";
import { Sidebar } from "./Sidebar";
import { TopBar } from "./TopBar";

/** Sidebar sizes in pixels. */
const SIDEBAR = { default: 240, min: 180, max: 360, collapsed: 48 };

export function AppShell() {
  const { view, setView, setSidebarCollapsed, layoutEpoch } = useUi();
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

  const onShortcut = useCallback(
    (a: ShortcutAction) => (a.type === "toggleSidebar" ? toggleSidebar() : setView(a.view)),
    [toggleSidebar, setView],
  );
  useShortcuts(onShortcut);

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
          if (!collapsed) settings.set(KEYS.sidebarWidth, Math.round(size.inPixels));
        }}
      >
        <Sidebar onToggle={toggleSidebar} />
      </Panel>
      <Separator className="w-px bg-border transition-colors data-[separator]:hover:bg-primary/60" />
      <Panel id="content" minSize={480}>
        <div className="flex h-full flex-col">
          <TopBar onToggleSidebar={toggleSidebar} />
          <main className="min-h-0 flex-1 overflow-auto">
            {view === "dashboard" && <DashboardPage />}
            {view === "projects" && <ProjectsPage />}
            {view === "sessions" && <SessionsPage />}
            {view === "providers" && <ProvidersPage />}
            {view === "settings" && <SettingsPage />}
          </main>
        </div>
      </Panel>
    </Group>
  );
}
