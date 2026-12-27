import {
  FolderGit2,
  FolderOpen,
  FolderPlus,
  MessageSquare,
  GitBranch,
  GitCommitHorizontal,
  Play,
  RefreshCw,
  Trash2,
  X,
} from "lucide-react";
import { useEffect, useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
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
import { StatusPill } from "@/components/ui/status-pill";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { Rich } from "@/i18n/Rich";
import { gitSummary, relativeTime } from "@/lib/format";
import { errorMessage, ipc, type Project } from "@/lib/ipc";
import { commandLine } from "@/lib/tool-calls";
import { UnsavedTexts } from "@/features/files/UnsavedTexts";
import { useRequest } from "@/features/git/files";
import { ModelPicker } from "@/features/sessions/ModelPicker";
import { cn } from "@/lib/utils";
import { LeftoverCopies } from "./LeftoverCopies";
import { useAgents } from "@/stores/agents";
import { useProjects } from "@/stores/projects";
import { useUi } from "@/stores/ui";

function GitCell({ id }: { id: number }) {
  const entry = useProjects((s) => s.git[id]);
  if (!entry || entry.loading) return <span className="text-muted-foreground">…</span>;
  if ("error" in entry) return <span className="text-destructive">{entry.error}</span>;
  const g = entry.status;
  return (
    <span className={cn(g.state !== "repo" && "text-muted-foreground")} title={gitSummary(g)}>
      {g.state === "repo" && <GitBranch className="mr-1 inline size-3.5 align-[-2px]" />}
      {gitSummary(g)}
    </span>
  );
}

function ProjectDetail({ project, onRemove }: { project: Project; onRemove(): void }) {
  const { currentId, open, openFolder, refreshGit } = useProjects();
  const entry = useProjects((s) => s.git[project.id]);
  const status = entry && !entry.loading && "status" in entry ? entry.status : null;
  const isCurrent = currentId === project.id;

  return (
    <SectionCard
      icon={FolderGit2}
      title={project.name}
      actions={
        <>
          {isCurrent ? (
            <StatusPill tone="ok" label={t("projects.current")} />
          ) : (
            <Button size="sm" onClick={() => open(project.id)}>
              <Play /> {t("common.open")}
            </Button>
          )}
          <Button size="sm" variant="outline" onClick={() => openFolder(project.id)}>
            <FolderOpen /> {t("projects.folder")}
          </Button>
          {status?.state === "repo" && (
            <Button
              size="sm"
              variant="outline"
              onClick={async () => {
                if (!isCurrent) await open(project.id);
                if (useProjects.getState().currentId === project.id) useUi.getState().setView("git");
              }}
            >
              <GitCommitHorizontal /> Git
            </Button>
          )}
          <Button size="sm" variant="destructive" onClick={onRemove}>
            <Trash2 /> {t("projects.removeEllipsis")}
          </Button>
        </>
      }
    >
      <dl className="grid grid-cols-[10rem_1fr] gap-x-4 gap-y-2 px-3 py-3">
        <dt className="text-muted-foreground">{t("projects.path")}</dt>
        <dd className="font-mono text-xs break-all select-text">{project.path}</dd>
        <dt className="text-muted-foreground">Git</dt>
        <dd className="flex items-center gap-2">
          <GitCell id={project.id} />
          <button
            type="button"
            title={t("projects.refreshGit")}
            onClick={() => refreshGit(project.id)}
            className="rounded p-0.5 text-muted-foreground hover:bg-accent hover:text-foreground"
          >
            <RefreshCw className="size-3.5" />
          </button>
        </dd>
        {status?.state === "repo" && (
          <>
            <dt className="text-muted-foreground">{t("projects.repository")}</dt>
            <dd className="font-mono text-xs break-all select-text">
              {status.toplevel}
              {status.toplevel.toLowerCase() !== project.path.toLowerCase() && (
                <span className="ml-2 font-sans text-warn">
                  {t("projects.parentRepository")}
                </span>
              )}
            </dd>
            {status.upstream && (
              <>
                <dt className="text-muted-foreground">{t("projects.upstream")}</dt>
                <dd>
                  {status.upstream}
                  {status.ahead !== null && ` · +${status.ahead} / -${status.behind ?? 0}`}
                </dd>
              </>
            )}
          </>
        )}
        {status?.state === "unavailable" && (
          <>
            <dt className="text-muted-foreground">{t("projects.gitError")}</dt>
            <dd className="text-destructive">{translateMessage(status.reason)}</dd>
          </>
        )}
        <dt className="text-muted-foreground">{t("projects.added")}</dt>
        <dd>{relativeTime(project.createdAt)}</dd>
        <dt className="text-muted-foreground">{t("projects.lastOpened")}</dt>
        <dd>{relativeTime(project.lastOpenedAt)}</dd>
      </dl>
      <LocalOnly key={`local-${project.id}`} project={project} />
      <PreferredChoice key={`preferred-${project.id}`} project={project} />
      <SetupCommand key={`setup-${project.id}`} project={project} />
      <OwnCommands key={`run-${project.id}`} project={project.id} />
      <OutsideFolders key={`folders-${project.id}`} project={project.id} />
      <AllowedCommands key={project.id} project={project.id} />
      <ProjectFile key={`file-${project.id}`} project={project.id} />
    </SectionCard>
  );
}

/** Lock on the models that this project may use. */
function LocalOnly({ project }: { project: Project }) {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const save = async (on: boolean) => {
    setBusy(true);
    try {
      const changed = await ipc.projectsSetLocalOnly(project.id, on);
      useProjects.setState((s) => ({ projects: s.projects.map((p) => (p.id === changed.id ? changed : p)) }));
      setFailure(null);
    } catch (e) {
      setFailure(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="space-y-1.5 border-t border-border px-3 py-3">
      <label className="flex items-center gap-2">
        <input type="checkbox" checked={project.localOnly} disabled={busy} onChange={(e) => void save(e.target.checked)} className="accent-primary" />
        {t("projects.localOnly")}
      </label>
      <p className="text-xs text-muted-foreground">{t("projects.localOnlyHint")}</p>
      {failure && <p className="text-xs text-destructive select-text">{failure}</p>}
    </div>
  );
}

/** Agent and model proposed first in this project. */
function PreferredChoice({ project }: { project: Project }) {
  const agents = useAgents((s) => s.agents);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const { preferredAgentId: agentId, preferredModel: model } = project;
  const save = async (agent: number | null, chosen: Project["preferredModel"]) => {
    setBusy(true);
    try {
      const changed = await ipc.projectsSetPreferred(project.id, agent, chosen);
      useProjects.setState((s) => ({ projects: s.projects.map((p) => (p.id === changed.id ? changed : p)) }));
      setFailure(null);
    } catch (e) {
      setFailure(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="space-y-1.5 border-t border-border px-3 py-3">
      <p className="text-muted-foreground">{t("projects.preferredTitle")}</p>
      <div className="flex flex-wrap gap-2">
        <select
          aria-label={t("inspector.agent")}
          value={agentId ?? ""}
          disabled={busy}
          onChange={(e) => void save(e.target.value ? Number(e.target.value) : null, model)}
          className="h-7 min-w-0 truncate rounded-md border border-input bg-input/30 px-2 text-xs outline-none focus-visible:border-ring disabled:opacity-60"
        >
          <option value="">{t("agents.assistant")}</option>
          {agents.map((a) => (
            <option key={a.id} value={a.id}>
              {a.name}
            </option>
          ))}
        </select>
        <ModelPicker
          value={model}
          disabled={busy}
          localOnly={project.localOnly}
          onChange={(m) => void save(agentId, m)}
          none={{ label: t("projects.preferredNoModel"), choose: () => void save(agentId, null) }}
        />
      </div>
      <p className="text-xs text-muted-foreground">{t("projects.preferredHint")}</p>
      {failure && <p className="text-xs text-destructive select-text">{failure}</p>}
    </div>
  );
}

/** Command typed in a terminal opened in each new copy of the project (its dependencies…). */
function SetupCommand({ project }: { project: Project }) {
  const saved = project.setupCommand ?? "";
  const [command, setCommand] = useState(saved);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const save = async () => {
    setBusy(true);
    try {
      const changed = await ipc.projectsSetSetup(project.id, command.trim() || null);
      useProjects.setState((s) => ({ projects: s.projects.map((p) => (p.id === changed.id ? changed : p)) }));
      setCommand(changed.setupCommand ?? "");
      setFailure(null);
    } catch (e) {
      setFailure(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="space-y-1.5 border-t border-border px-3 py-3">
      <label className="block text-muted-foreground" htmlFor={`setup-${project.id}`}>
        {t("projects.setupTitle")}
      </label>
      <div className="flex gap-2">
        <input
          id={`setup-${project.id}`}
          value={command}
          placeholder="npm install"
          onChange={(e) => setCommand(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && command.trim() !== saved && void save()}
          className="h-7 w-full rounded-md border border-input bg-input/30 px-2 font-mono text-xs outline-none select-text focus:border-ring"
        />
        <Button size="sm" variant="outline" disabled={busy || command.trim() === saved} onClick={() => void save()}>
          {command.trim() ? t("common.save") : t("projects.setupRemove")}
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">{t("projects.setupHint")}</p>
      {failure && <p className="text-xs text-destructive select-text">{translateMessage(failure)}</p>}
    </div>
  );
}

/** Commands launched from the top bar, in a terminal. */
function OwnCommands({ project }: { project: number }) {
  const [saved, setSaved] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const show = (own: string[]) => {
    setSaved(own.join("\n"));
    setText(own.join("\n"));
    setFailure(null);
  };
  useEffect(() => {
    let left = false;
    ipc.runCommands(project, null).then((l) => !left && show(l.own), (e) => !left && setFailure(errorMessage(e)));
    return () => {
      left = true;
    };
  }, [project]);
  const save = () => {
    setBusy(true);
    ipc
      .runCommandsSet(project, text.split("\n"))
      .then(show, (e) => setFailure(errorMessage(e)))
      .finally(() => setBusy(false));
  };
  return (
    <div className="space-y-1.5 border-t border-border px-3 py-3">
      <label className="block text-muted-foreground" htmlFor={`run-${project}`}>
        {t("run.title")}
      </label>
      <textarea
        id={`run-${project}`}
        value={text}
        rows={Math.min(Math.max(text.split("\n").length, 2), 10)}
        spellCheck={false}
        disabled={saved === null}
        placeholder={"npm run dev\ncargo run -- --port 8080"}
        onChange={(e) => setText(e.target.value)}
        className="w-full resize-none rounded-md border border-input bg-input/30 px-2 py-1 font-mono text-xs outline-none select-text focus:border-ring"
      />
      <div className="flex items-start gap-2">
        <p className="min-w-0 flex-1 text-xs text-muted-foreground">{t("run.hint")}</p>
        <Button size="sm" variant="outline" disabled={busy || saved === null || text === saved} onClick={save}>
          {t("common.save")}
        </Button>
      </div>
      {failure && <p className="text-xs text-destructive select-text">{translateMessage(failure)}</p>}
    </div>
  );
}

/** Folders that the agents can reach besides the project. */
function OutsideFolders({ project }: { project: number }) {
  const [epoch, setEpoch] = useState(0);
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const { data, error } = useRequest(() => ipc.foldersList(project), [project, epoch]);
  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await action();
      setFailure(null);
    } catch (e) {
      setFailure(errorMessage(e));
    } finally {
      setBusy(false);
      setEpoch((e) => e + 1);
    }
  };
  const add = (chosen: string) => run(() => ipc.foldersAdd(project, chosen).then(() => setPath("")));
  const browse = () =>
    run(async () => {
      const chosen = await ipc.projectsPickFolder(t("projects.foldersPick"));
      if (chosen) await ipc.foldersAdd(project, chosen);
    });
  return (
    <div className="space-y-1.5 border-t border-border px-3 py-3">
      <label className="block text-muted-foreground" htmlFor={`folders-${project}`}>
        {t("projects.foldersTitle")}
      </label>
      {!!data?.length && (
        <ul className="flex flex-col gap-1">
          {data.map((f) => (
            <li key={f.id} className="flex items-center gap-2">
              <span className="min-w-0 flex-1 font-mono text-xs break-all select-text">{f.path}</span>
              <label className="flex shrink-0 items-center gap-1.5 text-xs">
                <input
                  type="checkbox"
                  checked={f.canWrite}
                  disabled={busy}
                  onChange={(e) => void run(() => ipc.foldersSetWrite(f.id, e.target.checked))}
                  className="accent-primary"
                />
                {t("projects.foldersWrite")}
              </label>
              <button
                type="button"
                title={t("projects.foldersForget")}
                aria-label={t("projects.foldersForget")}
                disabled={busy}
                onClick={() => void run(() => ipc.foldersRemove(f.id))}
                className="shrink-0 rounded p-0.5 text-muted-foreground hover:bg-accent hover:text-destructive"
              >
                <X className="size-3.5" />
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="flex gap-2">
        <input
          id={`folders-${project}`}
          value={path}
          placeholder="\\NAS\docs"
          onChange={(e) => setPath(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && path.trim() && !busy && void add(path)}
          className="h-7 w-full rounded-md border border-input bg-input/30 px-2 font-mono text-xs outline-none select-text focus:border-ring"
        />
        <Button size="sm" variant="outline" disabled={busy || !path.trim()} onClick={() => void add(path)}>
          {t("projects.foldersAdd")}
        </Button>
        <Button size="sm" variant="outline" disabled={busy} onClick={() => void browse()}>
          {t("projects.foldersBrowse")}
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">{t("projects.foldersHint")}</p>
      {(error || failure) && <p className="text-xs text-destructive select-text">{error ?? failure}</p>}
    </div>
  );
}

/** Commands run without asking at the Autonomous level. They are added when answering a question. */
function AllowedCommands({ project }: { project: number }) {
  const [epoch, setEpoch] = useState(0);
  const [failure, setFailure] = useState<string | null>(null);
  const { data, error } = useRequest(() => ipc.allowedCommandsList(project), [project, epoch]);
  if (!error && !data?.length) return null;
  const remove = (id: number) =>
    ipc.allowedCommandsRemove(id).then(() => setEpoch((e) => e + 1), (e) => setFailure(errorMessage(e)));
  return (
    <div className="border-t border-border px-3 py-3">
      <p className="text-muted-foreground">{t("projects.allowedCommands")}</p>
      <ul className="mt-1.5 flex flex-col gap-1">
        {data?.map(({ id, command: [program, ...args] }) => (
          <li key={id} className="flex items-center gap-2">
            <span className="min-w-0 font-mono text-xs break-all select-text">{commandLine({ program, args })}</span>
            <button
              type="button"
              title={t("projects.forgetCommand")}
              onClick={() => void remove(id)}
              className="shrink-0 rounded p-0.5 text-muted-foreground hover:bg-accent hover:text-destructive"
            >
              <X className="size-3.5" />
            </button>
          </li>
        ))}
      </ul>
      {(error || failure) && <p className="mt-1 text-destructive">{error ?? failure}</p>}
    </div>
  );
}

/** `.kryn/project.toml`: environment of the commands, applied once the user approved this exact content. */
function ProjectFile({ project }: { project: number }) {
  const [epoch, setEpoch] = useState(0);
  const [failure, setFailure] = useState<string | null>(null);
  const { data, error } = useRequest(() => ipc.projectFileGet(project), [project, epoch]);
  if (!error && data?.content == null && !data?.error) return null;
  const reload = () => setEpoch((e) => e + 1);
  const act = (request: Promise<void>) =>
    request.then(
      () => {
        setFailure(null);
        reload();
      },
      (e) => {
        setFailure(errorMessage(e));
        reload();
      },
    );
  return (
    <div className="border-t border-border px-3 py-3">
      <div className="flex items-center gap-2">
        <p className="text-muted-foreground">{t("projects.fileTitle")}</p>
        {data?.content != null && (
          <StatusPill
            tone={!data.approved ? "warn" : data.error ? "error" : "ok"}
            label={
              !data.approved ? t("projects.fileWaiting") : data.error ? t("projects.fileNotApplied") : t("projects.fileApproved")
            }
          />
        )}
        <button
          type="button"
          title={t("projects.fileReload")}
          onClick={reload}
          className="rounded p-0.5 text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <RefreshCw className="size-3.5" />
        </button>
      </div>
      <p className="mt-1 text-xs text-muted-foreground">
        {!data?.approved ? t("projects.fileHint") : data.error ? t("projects.fileNotAppliedHint") : t("projects.fileApprovedHint")}
      </p>
      {data && data.inside.length > 0 && (
        <p className="mt-1 text-xs text-warn">
          {t("projects.fileInside", { folders: data.inside.map((f) => f || ".").join(", ") })}
        </p>
      )}
      {data?.content != null && (
        <pre className="mt-2 max-h-60 overflow-auto rounded-md border border-border bg-background/60 px-2.5 py-1.5 font-mono text-[0.6875rem] whitespace-pre-wrap select-text">
          {data.content}
        </pre>
      )}
      {data?.error && <p className="mt-1 whitespace-pre-wrap text-destructive select-text">{translateMessage(data.error)}</p>}
      {(error || failure) && <p className="mt-1 text-destructive">{translateMessage(error ?? failure ?? "")}</p>}
      {data?.content != null && !data.approved && !data.error && (
        <Button size="sm" className="mt-2" onClick={() => void act(ipc.projectFileApprove(project, data.content ?? ""))}>
          {t("projects.fileApprove")}
        </Button>
      )}
      {data?.approved && (
        <Button size="sm" variant="outline" className="mt-2" onClick={() => void act(ipc.projectFileRevoke(project))}>
          {t("projects.fileRevoke")}
        </Button>
      )}
    </div>
  );
}

export function ProjectsPage() {
  const { projects, currentId, error, open, pickAndAdd, remove, refreshGit, clearError } =
    useProjects();
  const [selectedId, setSelectedId] = useState<number | null>(currentId);
  const [confirmRemove, setConfirmRemove] = useState<Project | null>(null);
  const selected = projects.find((p) => p.id === selectedId) ?? null;

  // Git state of every listed project, fetched lazily (can be slow on big repositories).
  const git = useProjects((s) => s.git);
  useEffect(() => {
    for (const p of projects) if (!git[p.id]) void refreshGit(p.id);
  }, [projects, git, refreshGit]);

  const add = async () => {
    const p = await pickAndAdd();
    if (p) setSelectedId(p.id);
  };

  return (
    <div className="flex flex-col gap-4 p-4">
      <div className="flex items-center gap-3">
        <p className="text-muted-foreground">
          {t("projects.intro")}
        </p>
        <Button className="ml-auto" onClick={add}>
          <FolderPlus /> {t("projects.addFolder")}
        </Button>
      </div>

      {error && (
        <div className="flex items-start gap-2 rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-destructive">
          <span className="flex-1 select-text">{error}</span>
          <button type="button" onClick={clearError} title={t("common.close")}>
            <X className="size-4" />
          </button>
        </div>
      )}

      <div className="flex items-center gap-3 rounded-lg border border-border bg-card/60 px-3 py-2">
        <MessageSquare className="size-4 shrink-0 text-muted-foreground" />
        <div className="min-w-0">
          <p className="font-medium">{t("projects.withoutTitle")}</p>
          <p className="text-xs text-muted-foreground">{t("projects.withoutText")}</p>
        </div>
        <Button size="sm" variant="outline" className="ml-auto" onClick={() => void open(null).then(() => useUi.getState().setView("sessions"))}>
          {t("common.open")}
        </Button>
      </div>

      <SectionCard icon={FolderGit2} title={t("projects.title", { n: projects.length })}>
        {projects.length === 0 ? (
          <p className="px-3 py-3 text-muted-foreground">
            {t("projects.empty")}
          </p>
        ) : (
          <table className="w-full table-fixed text-left">
            <thead className="text-xs text-muted-foreground">
              <tr className="border-b border-border">
                <th className="w-[22%] px-3 py-1.5 font-medium">{t("projects.name")}</th>
                <th className="w-[38%] px-3 py-1.5 font-medium">{t("projects.path")}</th>
                <th className="w-[25%] px-3 py-1.5 font-medium">Git</th>
                <th className="w-[15%] px-3 py-1.5 font-medium">{t("projects.lastOpened")}</th>
              </tr>
            </thead>
            <tbody>
              {projects.map((p) => (
                <tr
                  key={p.id}
                  onClick={() => setSelectedId(p.id)}
                  onDoubleClick={() => useProjects.getState().open(p.id)}
                  className={cn(
                    "cursor-default border-b border-border last:border-0 hover:bg-accent/60",
                    selectedId === p.id && "bg-primary/10",
                  )}
                >
                  <td className="truncate px-3 py-1.5 font-medium">
                    {p.id === currentId && (
                      <span className="mr-1.5 inline-block size-1.5 rounded-full bg-ok align-middle" title={t("projects.current")} />
                    )}
                    {p.name}
                  </td>
                  <td className="truncate px-3 py-1.5 font-mono text-xs text-muted-foreground" title={p.path}>
                    {p.path}
                  </td>
                  <td className="truncate px-3 py-1.5 text-xs">
                    <GitCell id={p.id} />
                  </td>
                  <td className="px-3 py-1.5 text-xs text-muted-foreground">
                    {relativeTime(p.lastOpenedAt)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </SectionCard>

      {selected && <ProjectDetail project={selected} onRemove={() => setConfirmRemove(selected)} />}

      <LeftoverCopies />

      <AlertDialog open={confirmRemove !== null} onOpenChange={(o) => !o && setConfirmRemove(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("projects.removeTitle", { name: confirmRemove?.name ?? "" })}</AlertDialogTitle>
            <AlertDialogDescription>
              <Rich
                text={t("projects.removeText")}
                parts={{ path: <code className="font-mono text-xs">{confirmRemove?.path}</code> }}
              />
            </AlertDialogDescription>
          </AlertDialogHeader>
          <UnsavedTexts of={(place) => place.project === confirmRemove?.id} />
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => {
                if (confirmRemove) void remove(confirmRemove.id);
                if (confirmRemove?.id === selectedId) setSelectedId(null);
                setConfirmRemove(null);
              }}
            >
              {t("common.remove")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
