import { Plus, X } from "lucide-react";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { ModelPicker } from "@/features/sessions/ModelPicker";
import { forAlone, preferredAlone, usualModel } from "@/features/sessions/useChatModels";
import { t } from "@/i18n";
import { agentModel } from "@/lib/agent-model";
import { errorMessage, ipc, type ProjectCheck } from "@/lib/ipc";
import { useAgents } from "@/stores/agents";
import { useDuels } from "@/stores/duels";
import { useCurrentProject, useProjects } from "@/stores/projects";
import type { LastModel } from "@/stores/sessions";
import { Ranking } from "./Ranking";

const MIN = 2;
const MAX = 4;

interface Row {
  key: number;
  agentId: number | null;
  choice: LastModel | null;
}

/** Form of a new duel. */
export function NewDuel({ onCancel, onStarted }: { onCancel?: () => void; onStarted(): void }) {
  const project = useCurrentProject();
  const git = useProjects((s) => (project ? s.git[project.id] : undefined));
  const agents = useAgents((s) => s.agents);
  const routes = useAgents((s) => s.routes);
  const { request, error } = useDuels();
  const { setRequest, create } = useDuels.getState();
  const [rows, setRows] = useState<Row[]>(() => [
    { key: 0, agentId: null, choice: forAlone(usualModel(preferredAlone(project)), project)?.model ?? null },
    { key: 1, agentId: null, choice: null },
  ]);
  const [autonomous, setAutonomous] = useState(true);
  const [command, setCommand] = useState("");
  const [known, setKnown] = useState<ProjectCheck | null>(null);
  const [notRead, setNotRead] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const projectId = project?.id;
  useEffect(() => {
    if (projectId === undefined) return;
    ipc.checksGet(projectId).then(
      (c) => {
        setKnown(c);
        setCommand(c.check?.command ?? c.suggestion ?? "");
      },
      (e) => setNotRead(errorMessage(e)),
    );
  }, [projectId]);
  if (!project) return null;
  const status = git && !git.loading && "status" in git && git.status.state === "repo" ? git.status : null;
  const notCommitted = status ? status.changed + status.conflicted + status.untracked : 0;
  const change = (key: number, p: Partial<Row>) => setRows((all) => all.map((r) => (r.key === key ? { ...r, ...p } : r)));
  const ready = request.trim() !== "" && rows.every((r) => r.choice !== null);
  const submit = async () => {
    setBusy(true);
    const started = await create({
      projectId: project.id,
      request,
      autonomous,
      check: command.trim() ? { command, timeoutS: known?.check?.timeoutS ?? known?.defaultTimeoutS ?? 600 } : null,
      contestants: rows.flatMap((r) => (r.choice ? { agentId: r.agentId, providerId: r.choice.providerId, model: r.choice.model } : [])),
    });
    setBusy(false);
    if (started) onStarted();
  };
  return (
    <form
      className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      <p className="text-muted-foreground">{t("duels.intro")}</p>
      <label htmlFor="duel-request" className="font-medium">{t("duels.request")}</label>
      <textarea
        id="duel-request"
        value={request}
        rows={5}
        maxLength={20_000}
        placeholder={t("duels.requestHint")}
        onChange={(e) => setRequest(e.target.value)}
        className="w-full shrink-0 resize-y rounded-md border border-input bg-input/30 px-2.5 py-2 leading-relaxed outline-none select-text focus-visible:border-ring"
      />
      <span className="font-medium">{t("duels.contestants")}</span>
      <div className="flex flex-col items-start gap-2">
        {rows.map((r, i) => (
          <div key={r.key} className="flex max-w-full items-center gap-2">
            <span className="w-4 shrink-0 text-right font-mono text-xs text-muted-foreground">{i + 1}</span>
            <select
              aria-label={t("inspector.agent")}
              value={r.agentId ?? ""}
              onChange={(e) => {
                const agent = agents.find((a) => a.id === Number(e.target.value)) ?? null;
                const own = agent && forAlone(agentModel(agent, routes, preferredAlone(project)), project)?.model;
                change(r.key, { agentId: agent?.id ?? null, ...(own && { choice: own }) });
              }}
              className="h-8 min-w-0 shrink truncate rounded-md border border-input bg-input/30 px-2 text-xs outline-none focus-visible:border-ring"
            >
              <option value="">{t("agents.assistant")}</option>
              {agents.map((a) => (
                <option key={a.id} value={a.id}>{a.name}</option>
              ))}
            </select>
            <ModelPicker value={r.choice} onChange={(choice) => change(r.key, { choice })} className="h-8" agy="alone" localOnly={project.localOnly} />
            {rows.length > MIN && (
              <Button type="button" size="icon-sm" variant="ghost" aria-label={t("duels.remove")} title={t("duels.remove")} onClick={() => setRows(rows.filter((x) => x !== r))}>
                <X />
              </Button>
            )}
          </div>
        ))}
        {rows.length < MAX && (
          <Button type="button" size="sm" variant="ghost" onClick={() => setRows([...rows, { key: Math.max(...rows.map((r) => r.key)) + 1, agentId: null, choice: null }])}>
            <Plus /> {t("duels.add")}
          </Button>
        )}
      </div>
      <p className="text-xs text-muted-foreground">{t("duels.modelsHint")}</p>
      <Ranking />
      <label htmlFor="duel-check" className="font-medium">{t("duels.command")}</label>
      <input
        id="duel-check"
        value={command}
        placeholder={t("duels.noCommand")}
        onChange={(e) => setCommand(e.target.value)}
        className="h-8 w-full max-w-[32.5rem] shrink-0 rounded-md border border-input bg-input/30 px-2 font-mono text-xs outline-none select-text focus-visible:border-ring"
      />
      {notRead && <p className="text-xs text-destructive">{notRead}</p>}
      <p className={command.trim() ? "text-xs text-warn" : "text-xs text-muted-foreground"}>{t(command.trim() ? "duels.commandHint" : "duels.noCommandHint")}</p>
      <label className="flex items-start gap-2">
        <input type="checkbox" checked={autonomous} onChange={(e) => setAutonomous(e.target.checked)} className="mt-0.5 accent-primary" />
        <span>
          {t("duels.autonomous")}
          <span className="block text-xs text-muted-foreground">{t("duels.autonomousHint")}</span>
        </span>
      </label>
      {project.setupCommand && (
        <p className="text-xs text-muted-foreground">
          {t("duels.setupWillRun")} <code className="font-mono">{project.setupCommand}</code>
        </p>
      )}
      {notCommitted > 0 && <p className="text-xs text-warn">{t("duels.notCommitted", { count: notCommitted })}</p>}
      <div className="flex items-center gap-2">
        <Button type="submit" disabled={busy || !ready}>{t("duels.start")}</Button>
        {onCancel && (
          <Button type="button" variant="ghost" onClick={onCancel}>{t("common.cancel")}</Button>
        )}
      </div>
      {error && <p className="text-xs text-destructive select-text">{error}</p>}
    </form>
  );
}
