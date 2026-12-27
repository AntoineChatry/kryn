import {
  Activity,
  Blocks,
  Bot,
  CalendarClock,
  ChevronDown,
  ChevronUp,
  FolderGit2,
  FolderTree,
  GitBranch,
  GitCommitHorizontal,
  GraduationCap,
  LayoutDashboard,
  ListTodo,
  MessagesSquare,
  PanelLeftClose,
  PanelRightClose,
  ScrollText,
  Server,
  Settings,
  UsersRound,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useState } from "react";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { useArrangement, type MenuView } from "@/lib/arrangement";
import { formatBytes } from "@/lib/format";
import { ipc } from "@/lib/ipc";
import { useShortcutHint } from "@/lib/shortcuts";
import { cn } from "@/lib/utils";
import { useCurrentProject, useProjects } from "@/stores/projects";
import { useProviders } from "@/stores/providers";
import { useSchedules } from "@/stores/schedules";
import { useSessions } from "@/stores/sessions";
import { useUi, type View } from "@/stores/ui";

interface NavItem {
  view: View;
  icon: LucideIcon;
}

// Only screens that exist (docs/DESIGN.md I9). Models are managed in Providers
// (list, parameters, default model): no separate Models screen.
const ICONS: Record<MenuView, LucideIcon> = {
  dashboard: LayoutDashboard,
  projects: FolderGit2,
  sessions: MessagesSquare,
  plans: ListTodo,
  schedules: CalendarClock,
  files: FolderTree,
  git: GitCommitHorizontal,
  agents: UsersRound,
  providers: Server,
  mcp: Blocks,
  skills: GraduationCap,
  monitoring: Activity,
  logs: ScrollText,
};

/** Runtime state of the enabled providers, from runtime_status. */
function RuntimeSection({ collapsed }: { collapsed: boolean }) {
  const runtime = useProviders((s) => s.runtime);
  const setView = useUi((s) => s.setView);
  if (runtime === null || collapsed) return null;

  return (
    <div className="mx-2 mb-2 flex flex-col gap-1 px-1">
      <span className="px-1 text-xs font-medium tracking-wide text-muted-foreground uppercase">{t("sidebar.runtime")}</span>
      {runtime.length === 0 ? (
        <button type="button" onClick={() => setView("providers")} className="px-1 text-left text-[0.8125rem] text-muted-foreground hover:text-foreground">
          {t("sidebar.noProvider")}
        </button>
      ) : (
        runtime.map((r) => {
          const vram = r.loaded?.reduce((a, m) => a + (m.vramBytes ?? 0), 0) ?? 0;
          const status = !r.reachable
            ? t("common.unreachable")
            : r.loaded === null
              ? t("sidebar.online")
              : r.loaded.length === 0
                ? t("sidebar.noModelLoaded")
                : `${t("sidebar.loaded", { count: r.loaded.length })}${vram > 0 ? ` · ${formatBytes(vram)} VRAM` : ""}`;
          const title = r.reachable
            ? (r.loaded?.map((m) => m.id).join("\n") || status)
            : r.error ? translateMessage(r.error) : t("common.unreachable");
          return (
            <button
              key={r.id}
              type="button"
              title={title}
              onClick={() => setView("providers")}
              className="flex items-center gap-2 rounded-md px-1 py-1 text-left text-[0.8125rem] hover:bg-sidebar-accent"
            >
              <span className={cn("size-2 shrink-0 rounded-full", r.reachable ? "bg-ok" : "bg-destructive")} />
              <span className="max-w-3/5 shrink-0 truncate">{r.name}</span>
              <span className="ml-auto min-w-0 truncate text-muted-foreground">{status}</span>
            </button>
          );
        })
      )}
    </div>
  );
}

/** Current project card (concept2), only when a project is open. */
function CurrentProjectCard({ collapsed }: { collapsed: boolean }) {
  const project = useCurrentProject();
  const git = useProjects((s) => (project ? s.git[project.id] : undefined));
  const setView = useUi((s) => s.setView);
  if (!project) return null;
  const branch =
    git && !git.loading && "status" in git && git.status.state === "repo"
      ? (git.status.branch ?? t("git.detached"))
      : null;

  if (collapsed) {
    return (
      <button
        type="button"
        title={t("sidebar.currentProjectNamed", { name: project.name })}
        onClick={() => setView("projects")}
        className="mx-auto mb-2 flex size-8 items-center justify-center rounded-md text-muted-foreground hover:bg-sidebar-accent"
      >
        <FolderGit2 className="size-4" strokeWidth={1.75} />
      </button>
    );
  }
  return (
    <button
      type="button"
      onClick={() => setView("projects")}
      className="mx-2 mb-2 flex flex-col gap-1 rounded-lg border border-sidebar-border bg-card/60 px-3 py-2 text-left hover:bg-sidebar-accent"
    >
      <span className="text-xs text-muted-foreground">{t("sidebar.currentProject")}</span>
      <span className="truncate text-[0.9375rem] font-medium">{project.name}</span>
      {branch && (
        <span className="flex items-center gap-1 truncate text-[0.8125rem] text-muted-foreground">
          <GitBranch className="size-4 shrink-0" /> {branch}
        </span>
      )}
    </button>
  );
}
const SETTINGS: NavItem = { view: "settings", icon: Settings };

/** A session of any project waits for a decision. Only looked for when the Dashboard, which shows it, is hidden. */
function useAwaiting(wanted: boolean): boolean {
  const tick = useSessions((s) => s.statusTick);
  const [awaiting, setAwaiting] = useState(false);
  useEffect(() => {
    if (!wanted) return;
    let current = true;
    ipc.sessionsActive().then((all) => current && setAwaiting(all.some((s) => s.awaiting)), () => {});
    return () => {
      current = false;
    };
  }, [wanted, tick]);
  return wanted && awaiting;
}

export function Sidebar({ onToggle }: { onToggle(): void }) {
  const { view, setView, sidebarCollapsed: collapsed, status } = useUi();
  const sidebarHint = useShortcutHint("toggleSidebar");
  const missed = useSchedules((s) => s.schedules?.some((x) => x.missedAt !== null) ?? false);
  const { menu, menuHidden, footerHidden, menuSide } = useArrangement();
  const CloseIcon = menuSide === "left" ? PanelLeftClose : PanelRightClose;
  const awaiting = useAwaiting(menuHidden.includes("dashboard"));
  const alert: Partial<Record<View, string>> = {};
  if (missed) alert.schedules = t("schedules.oneMissed");
  if (awaiting) alert.dashboard = t("sidebar.awaiting");
  const [othersOpen, setOthersOpen] = useState(false);
  // A hidden screen is in the menu while it is shown, or while it has something to say.
  const shown = menu.filter((v) => !menuHidden.includes(v) || (v === view && !othersOpen) || alert[v] !== undefined);
  const others = menu.filter((v) => !shown.includes(v));
  const othersLabel = t(othersOpen ? "sidebar.fewer" : "sidebar.others");

  const item = (it: NavItem) => {
    const active = view === it.view;
    return (
      <button
        key={it.view}
        type="button"
        title={collapsed ? t(`nav.${it.view}`) : undefined}
        aria-current={active ? "page" : undefined}
        onClick={() => setView(it.view)}
        className={cn(
          "flex h-10 w-full shrink-0 items-center gap-3 rounded-md px-3 text-left text-[0.9375rem]",
          active
            ? "bg-primary/12 text-foreground"
            : "text-muted-foreground hover:bg-sidebar-accent hover:text-sidebar-accent-foreground",
          collapsed && "justify-center px-0",
        )}
      >
        <it.icon
          className={cn("size-5 shrink-0", active && "text-primary")}
          strokeWidth={1.75}
        />
        {!collapsed && <span className="truncate">{t(`nav.${it.view}`)}</span>}
        {alert[it.view] && (
          <span className={cn("size-2 shrink-0 rounded-full bg-warn", !collapsed && "ml-auto")} role="img" aria-label={alert[it.view]} title={alert[it.view]} />
        )}
      </button>
    );
  };

  return (
    <nav className="flex h-full flex-col bg-sidebar">
      <div className={cn("flex h-12 items-center gap-2.5 px-3", collapsed && "justify-center px-0")}>
        <div className="flex size-7 shrink-0 items-center justify-center rounded-md bg-primary">
          <Bot className="size-4 text-white" strokeWidth={2} />
        </div>
        {!collapsed && (
          <>
            <span className="flex-1 truncate text-[1rem] font-semibold">Kryn</span>
            <button
              type="button"
              onClick={onToggle}
              title={t("sidebar.collapse") + sidebarHint}
              className="rounded-md p-1 text-muted-foreground hover:bg-sidebar-accent hover:text-foreground"
            >
              <CloseIcon className="size-4" strokeWidth={1.75} />
            </button>
          </>
        )}
      </div>

      <div className="flex min-h-0 flex-col gap-0.5 overflow-y-auto px-2 pt-1">
        {shown.map((v) => item({ view: v, icon: ICONS[v] }))}
        {others.length > 0 && (
          <button
            type="button"
            aria-expanded={othersOpen}
            title={collapsed ? othersLabel : undefined}
            onClick={() => setOthersOpen(!othersOpen)}
            className={cn(
              "flex h-8 w-full shrink-0 items-center gap-3 rounded-md px-3 text-left text-[0.8125rem] text-muted-foreground hover:bg-sidebar-accent hover:text-sidebar-accent-foreground",
              collapsed && "justify-center px-0",
            )}
          >
            {othersOpen ? <ChevronUp className="size-5 shrink-0" strokeWidth={1.75} /> : <ChevronDown className="size-5 shrink-0" strokeWidth={1.75} />}
            {!collapsed && <span className="truncate">{othersLabel}</span>}
          </button>
        )}
        {othersOpen && others.map((v) => item({ view: v, icon: ICONS[v] }))}
      </div>
      <div className="mx-3 my-2 border-t border-sidebar-border" />
      <div className="flex flex-col gap-0.5 px-2">{item(SETTINGS)}</div>

      <div className="mt-auto" />
      {!footerHidden.includes("servers") && <RuntimeSection collapsed={collapsed} />}
      {!footerHidden.includes("project") && <CurrentProjectCard collapsed={collapsed} />}
      <div className="px-3 pb-2.5 font-mono text-[0.6875rem] text-muted-foreground">
        {!collapsed && status && `v${status.version}`}
      </div>
    </nav>
  );
}
