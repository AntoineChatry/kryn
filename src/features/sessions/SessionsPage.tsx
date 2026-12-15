import { MessageSquarePlus, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { Group, Panel, Separator, type Layout } from "react-resizable-panels";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import { relativeTime, sessionTitle } from "@/lib/format";
import type { Session } from "@/lib/ipc";
import { KEYS, settings } from "@/lib/settings";
import { cn } from "@/lib/utils";
import { useCurrentProject } from "@/stores/projects";
import { type LastModel, useSessions } from "@/stores/sessions";
import { useUi } from "@/stores/ui";
import { AgentTerminal, useCommands } from "./AgentTerminal";
import { Conversation } from "./Conversation";
import { Inspector } from "./Inspector";
import { ModelPicker } from "./ModelPicker";

const STATUS_DOT: Record<Session["status"], string> = {
  idle: "bg-muted-foreground/40",
  running: "bg-ok animate-pulse",
  error: "bg-destructive",
  cancelled: "bg-paused",
  interrupted: "bg-warn",
};

function NewSession({ onCancel }: { onCancel?: () => void }) {
  const create = useSessions((s) => s.create);
  // Default model (star in Providers) first, otherwise the last one used.
  const [choice, setChoice] = useState<LastModel | null>(
    () => settings.get<LastModel | null>(KEYS.defaultModel, null) ?? settings.get<LastModel | null>(KEYS.lastModel, null),
  );
  return (
    <div className="flex flex-col gap-3 p-6">
      <h2 className="text-[15px] font-semibold">{t("sessions.new")}</h2>
      <p className="text-muted-foreground">
        {t("sessions.chooseModel")}
      </p>
      <div className="flex items-center gap-2">
        <ModelPicker value={choice} onChange={setChoice} className="h-8 max-w-[420px] text-[13px]" />
        <Button disabled={!choice} onClick={() => choice && create(choice.providerId, choice.model)}>
          {t("common.create")}
        </Button>
        {onCancel && (
          <Button variant="ghost" onClick={onCancel}>
            {t("common.cancel")}
          </Button>
        )}
      </div>
    </div>
  );
}

function SessionList({ onNew }: { onNew(): void }) {
  const { sessions, selectedId, select, remove } = useSessions();
  const [confirm, setConfirm] = useState<Session | null>(null);
  return (
    <div className="flex h-full flex-col">
      <div className="flex h-11 shrink-0 items-center gap-2 border-b border-border px-3">
        <span className="font-medium">{t("sessions.title")}</span>
        <Button size="sm" variant="ghost" className="ml-auto" onClick={onNew} title={t("sessions.new")}>
          <MessageSquarePlus /> {t("sessions.newShort")}
        </Button>
      </div>
      <ul className="min-h-0 flex-1 overflow-y-auto py-1">
        {sessions.map((s) => (
          <li key={s.id} className="group relative">
            <button
              type="button"
              onClick={() => select(s.id)}
              title={`${sessionTitle(s.title)}\n${s.model} · ${t(`sessions.status.${s.status}`)}`}
              className={cn(
                "flex w-full flex-col gap-0.5 px-3 py-1.5 text-left hover:bg-accent/60",
                s.id === selectedId && "bg-primary/10",
              )}
            >
              <span className="flex items-center gap-2">
                <span className={cn("size-1.5 shrink-0 rounded-full", s.awaiting ? "bg-warn animate-pulse" : STATUS_DOT[s.status])} />
                <span className="truncate pr-5">{sessionTitle(s.title)}</span>
              </span>
              <span className="truncate pl-3.5 text-[11px] text-muted-foreground">
                {s.awaiting ? <span className="text-warn">{t("sessions.awaiting")}</span> : s.model} ·{" "}
                {relativeTime(s.updatedAt)}
              </span>
            </button>
            <button
              type="button"
              title={t("sessions.delete")}
              onClick={() => setConfirm(s)}
              className="absolute top-1.5 right-2 hidden rounded p-0.5 text-muted-foreground group-hover:block hover:text-destructive"
            >
              <Trash2 className="size-3.5" />
            </button>
          </li>
        ))}
      </ul>
      <AlertDialog open={confirm !== null} onOpenChange={(o) => !o && setConfirm(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("sessions.deleteTitle", { title: sessionTitle(confirm?.title ?? "") })}</AlertDialogTitle>
            <AlertDialogDescription>
              {t("sessions.deleteText")}
              {confirm?.status === "running" && ` ${t("sessions.deleteRunning")}`}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => {
                if (confirm) void remove(confirm.id);
                setConfirm(null);
              }}
            >
              {t("common.delete")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

export function SessionsPage() {
  const project = useCurrentProject();
  const setView = useUi((s) => s.setView);
  const layoutEpoch = useUi((s) => s.layoutEpoch);
  const { sessions, selectedId, loadProject } = useSessions();
  const [creating, setCreating] = useState(false);
  const selected = sessions.find((s) => s.id === selectedId) ?? null;
  const hasCommands = useCommands(selectedId).length > 0;
  const [terminalOpen, setTerminalOpen] = useState(() => settings.get(KEYS.terminalOpen, true));
  const showTerminal = (open: boolean) => {
    setTerminalOpen(open);
    settings.set(KEYS.terminalOpen, open);
  };

  useEffect(() => {
    void loadProject(project?.id ?? null);
  }, [project?.id, loadProject]);
  useEffect(() => setCreating(false), [selectedId]);

  if (!project) {
    return (
      <div className="flex flex-col items-start gap-3 p-6">
        <p className="text-muted-foreground">{t("sessions.needProject")}</p>
        <Button onClick={() => setView("projects")}>{t("sessions.goToProjects")}</Button>
      </div>
    );
  }

  const workspace = (
    <Group
      id="workspace"
      className="h-full"
      defaultLayout={settings.get<Layout | undefined>(KEYS.workspaceLayout, undefined)}
      onLayoutChanged={(layout, meta) => settings.set(KEYS.workspaceLayout, meta.requestedLayout ?? layout)}
    >
      <Panel id="sessions" defaultSize={230} minSize={170} maxSize={380} groupResizeBehavior="preserve-pixel-size">
        <SessionList onNew={() => setCreating(true)} />
      </Panel>
      <Separator className="w-px bg-border transition-colors data-[separator]:hover:bg-primary/60" />
      <Panel id="conversation" minSize={380}>
        {creating || !selected ? (
          <NewSession onCancel={selected ? () => setCreating(false) : undefined} />
        ) : (
          <Conversation
            key={selected.id}
            session={selected}
            terminal={hasCommands ? { open: terminalOpen, show: showTerminal } : null}
          />
        )}
      </Panel>
      <Separator className="w-px bg-border transition-colors data-[separator]:hover:bg-primary/60" />
      <Panel id="inspector" defaultSize={300} minSize={220} maxSize={560} groupResizeBehavior="preserve-pixel-size">
        <Inspector session={creating ? null : selected} />
      </Panel>
    </Group>
  );
  return (
    <Group key={layoutEpoch} id="workspace-rows" orientation="vertical" className="h-full">
      <Panel id="workspace-top" minSize={240}>
        {workspace}
      </Panel>
      {selected && !creating && hasCommands && terminalOpen && (
        <>
          <Separator className="h-px bg-border transition-colors data-[separator]:hover:bg-primary/60" />
          <Panel
            id="terminal"
            defaultSize={settings.get(KEYS.terminalHeight, 200)}
            minSize={90}
            groupResizeBehavior="preserve-pixel-size"
            onResize={(size) => settings.set(KEYS.terminalHeight, Math.round(size.inPixels))}
          >
            <AgentTerminal sessionId={selected.id} onClose={() => showTerminal(false)} />
          </Panel>
        </>
      )}
    </Group>
  );
}
