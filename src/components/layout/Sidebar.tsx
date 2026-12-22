import {
  Activity,
  Blocks,
  Bot,
  CalendarClock,
  FolderGit2,
  FolderTree,
  GitBranch,
  GitCommitHorizontal,
  GraduationCap,
  LayoutDashboard,
  ListTodo,
  MessagesSquare,
  PanelLeftClose,
  ScrollText,
  Server,
  Settings,
  UsersRound,
  type LucideIcon,
} from "lucide-react";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { formatBytes } from "@/lib/format";
import { useShortcutHint } from "@/lib/shortcuts";
import { cn } from "@/lib/utils";
import { useCurrentProject, useProjects } from "@/stores/projects";
import { useProviders } from "@/stores/providers";
import { useSchedules } from "@/stores/schedules";
import { useUi, type View } from "@/stores/ui";

interface NavItem {
  view: View;
  icon: LucideIcon;
}

// Only screens that exist (docs/DESIGN.md I9). Models are managed in Providers
// (list, parameters, default model): no separate Models screen.
const PRIMARY: NavItem[] = [
  { view: "dashboard", icon: LayoutDashboard },
  { view: "projects", icon: FolderGit2 },
  { view: "sessions", icon: MessagesSquare },
  { view: "plans", icon: ListTodo },
  { view: "schedules", icon: CalendarClock },
  { view: "files", icon: FolderTree },
  { view: "git", icon: GitCommitHorizontal },
  { view: "agents", icon: UsersRound },
  { view: "providers", icon: Server },
  { view: "mcp", icon: Blocks },
  { view: "skills", icon: GraduationCap },
  { view: "monitoring", icon: Activity },
  { view: "logs", icon: ScrollText },
];

/** Runtime state of the enabled providers, from runtime_status. */
function RuntimeSection({ collapsed }: { collapsed: boolean }) {
  const runtime = useProviders((s) => s.runtime);
  const setView = useUi((s) => s.setView);
  if (runtime === null || collapsed) return null;

  return (
    <div className="mx-2 mb-2 flex flex-col gap-1 px-1">
      <span className="px-1 text-xs font-medium tracking-wide text-muted-foreground uppercase">{t("sidebar.runtime")}</span>
      {runtime.length === 0 ? (
        <button type="button" onClick={() => setView("providers")} className="px-1 text-left text-[13px] text-muted-foreground hover:text-foreground">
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
              className="flex items-center gap-2 rounded-md px-1 py-1 text-left text-[13px] hover:bg-sidebar-accent"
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
      <span className="truncate text-[15px] font-medium">{project.name}</span>
      {branch && (
        <span className="flex items-center gap-1 truncate text-[13px] text-muted-foreground">
          <GitBranch className="size-4 shrink-0" /> {branch}
        </span>
      )}
    </button>
  );
}
const SECONDARY: NavItem[] = [{ view: "settings", icon: Settings }];

export function Sidebar({ onToggle }: { onToggle(): void }) {
  const { view, setView, sidebarCollapsed: collapsed, status } = useUi();
  const sidebarHint = useShortcutHint("toggleSidebar");
  const missed = useSchedules((s) => s.schedules?.some((x) => x.missedAt !== null) ?? false);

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
          "flex h-10 w-full shrink-0 items-center gap-3 rounded-md px-3 text-left text-[15px]",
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
        {it.view === "schedules" && missed && (
          <span className={cn("size-2 shrink-0 rounded-full bg-warn", !collapsed && "ml-auto")} role="img" aria-label={t("schedules.oneMissed")} title={t("schedules.oneMissed")} />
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
            <span className="flex-1 truncate text-[16px] font-semibold">Kryn</span>
            <button
              type="button"
              onClick={onToggle}
              title={t("sidebar.collapse") + sidebarHint}
              className="rounded-md p-1 text-muted-foreground hover:bg-sidebar-accent hover:text-foreground"
            >
              <PanelLeftClose className="size-4" strokeWidth={1.75} />
            </button>
          </>
        )}
      </div>

      <div className="flex flex-col gap-0.5 px-2 pt-1">{PRIMARY.map(item)}</div>
      <div className="mx-3 my-2 border-t border-sidebar-border" />
      <div className="flex flex-col gap-0.5 px-2">{SECONDARY.map(item)}</div>

      <div className="mt-auto" />
      <RuntimeSection collapsed={collapsed} />
      <CurrentProjectCard collapsed={collapsed} />
      <div className="px-3 pb-2.5 font-mono text-[11px] text-muted-foreground">
        {!collapsed && status && `v${status.version}`}
      </div>
    </nav>
  );
}
