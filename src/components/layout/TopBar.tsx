import { GitBranch, Globe, PanelBottom, PanelLeft, Search, Settings } from "lucide-react";
import { StatusPill } from "@/components/ui/status-pill";
import { useSearch } from "@/features/sessions/SearchDialog";
import { RunMenu } from "@/features/terminal/RunMenu";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { useShortcutHint } from "@/lib/shortcuts";
import { cn } from "@/lib/utils";
import { usePreview } from "@/stores/preview";
import { useCurrentProject, useProjects } from "@/stores/projects";
import { useUpdates } from "@/stores/updates";
import { useUi } from "@/stores/ui";

const iconButton =
  "rounded-md p-1.5 text-muted-foreground hover:bg-accent hover:text-foreground";

export function TopBar({ onToggleSidebar, panelShown, onTogglePanel }: {
  onToggleSidebar(): void;
  panelShown: boolean;
  onTogglePanel(): void;
}) {
  const { view, setView, status, persistError, unsentError, autoBackup, sidebarCollapsed } = useUi();
  const project = useCurrentProject();
  const preview = usePreview();
  const update = useUpdates((s) => s.found);
  const terminalHint = useShortcutHint("toggleTerminal");
  const sidebarHint = useShortcutHint("toggleSidebar");
  const searchHint = useShortcutHint("search");
  const settingsHint = useShortcutHint("go.settings");
  const git = useProjects((s) => (project ? s.git[project.id] : undefined));
  const branch =
    git && !git.loading && "status" in git && git.status.state === "repo"
      ? (git.status.branch ?? t("git.detached"))
      : null;

  // App state: only real signals (storage health, persistence failures).
  const problem = status?.storageError
    ? t("topbar.storageError", { error: status.storageError })
    : persistError
      ? t("topbar.persistError", { error: persistError })
      : unsentError
        ? t("topbar.unsentError", { error: unsentError })
        : autoBackup?.error
          ? t("topbar.backupError", { error: translateMessage(autoBackup.error) })
          : null;

  return (
    <header className="flex h-12 shrink-0 items-center gap-3 border-b border-border px-4">
      {/* Active project, breadcrumb style. */}
      {project ? (
        <button
          type="button"
          onClick={() => setView("projects")}
          title={project.path}
          className="flex items-center gap-1.5 rounded-md px-1.5 py-1 text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <span className="max-w-[220px] truncate font-medium text-foreground">{project.name}</span>
          {branch && (
            <span className="flex items-center gap-1 text-xs">
              <GitBranch className="size-3.5" /> {branch}
            </span>
          )}
        </button>
      ) : (
        <span className="text-muted-foreground">{t("topbar.noProject")}</span>
      )}
      <span className="text-muted-foreground">/</span>
      <h1 className="text-[15px] font-semibold">{t(`nav.${view}`)}</h1>
      {problem ? (
        <StatusPill tone="error" label={problem} title={problem} className="max-w-[480px]" />
      ) : (
        status && <StatusPill tone="ok" label={t("topbar.ready")} />
      )}

      {/* Layout controls (concept): one button per panel that exists. */}
      <div className="ml-auto flex items-center gap-1">
        {update && (
          <button
            type="button"
            onClick={() => useUpdates.getState().setOpen(true)}
            className="mr-1 rounded-full bg-primary/15 px-2.5 py-0.5 text-xs text-foreground hover:bg-primary/25"
          >
            {t("updates.see", { version: update.version })}
          </button>
        )}
        {project && <RunMenu key={project.id} project={project} className={iconButton} />}
        <button
          type="button"
          onClick={() => useSearch.getState().setOpen(true)}
          title={t("search.title") + searchHint}
          className={iconButton}
        >
          <Search className="size-4" strokeWidth={1.75} />
        </button>
        <div className="mx-1 h-4 w-px bg-border" />
        <button
          type="button"
          onClick={onToggleSidebar}
          title={(sidebarCollapsed ? t("sidebar.show") : t("sidebar.hide")) + sidebarHint}
          className={cn(iconButton, !sidebarCollapsed && "text-foreground")}
        >
          <PanelLeft className="size-4" strokeWidth={1.75} />
        </button>
        <button
          type="button"
          onClick={onTogglePanel}
          aria-pressed={panelShown}
          title={`${panelShown ? t("terminals.hide") : t("terminals.show")}${terminalHint}`}
          className={cn(iconButton, panelShown && "text-foreground")}
        >
          <PanelBottom className="size-4" strokeWidth={1.75} />
        </button>
        <button
          type="button"
          onClick={() => preview.setOpen(!preview.open)}
          aria-pressed={preview.open}
          title={preview.open ? t("preview.hide") : t("preview.show")}
          className={cn(iconButton, preview.open && "text-foreground")}
        >
          <Globe className="size-4" strokeWidth={1.75} />
        </button>
        <div className="mx-1 h-4 w-px bg-border" />
        <button
          type="button"
          onClick={() => setView("settings")}
          title={t("topbar.settings") + settingsHint}
          className={iconButton}
        >
          <Settings className="size-4" strokeWidth={1.75} />
        </button>
      </div>
    </header>
  );
}
