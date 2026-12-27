import { RefreshCw } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { editFile } from "@/features/files/shown";
import { useRequest } from "@/features/git/files";
import { MergeDialog } from "@/features/git/MergeDialog";
import { answers as answerer } from "@/features/agents/identity";
import { formatNumber, t } from "@/i18n";
import { answerCost, formatCost, priceOf, providerOf, totalCost } from "@/lib/cost";
import { formatBytes, formatContext, formatShare, relativeTime, sessionTitle } from "@/lib/format";
import { errorMessage, ipc, type Message, type ModelParams, type ProjectInstructions, type Session, type SideUse, type Worktree } from "@/lib/ipc";
import { hasSkills, visibleText } from "@/lib/tool-calls";
import { currentSummary } from "@/lib/summary";
import { cn } from "@/lib/utils";
import { useCosts } from "@/stores/costs";
import { useCurrentProject } from "@/stores/projects";
import { useProviders } from "@/stores/providers";
import { useUi } from "@/stores/ui";
import { useSessions } from "@/stores/sessions";
import { useSide } from "@/stores/side";
import { formatMs, useSessionStatus } from "./Conversation";
import { NA, Row, Section } from "./inspector-parts";
import { ChangesTab, FilesTab, ToolsTab } from "./WorkTabs";

const TABS = { context: ContextTab, files: FilesTab, changes: ChangesTab, tools: ToolsTab, details: DetailsTab };
type Tab = keyof typeof TABS;
/** The others are about the tools of Kryn. */
const AGY_TABS: Tab[] = ["context", "details"];

function AgyContext() {
  return (
    <Section title={t("inspector.modelContext")}>
      <p className="text-xs text-muted-foreground">{t("antigravity.context")}</p>
    </Section>
  );
}

function describeParams(p: ModelParams | undefined): string {
  if (!p) return t("inspector.serverValues");
  const parts = [
    p.temperature !== undefined && t("inspector.pTemperature", { v: p.temperature }),
    p.topP !== undefined && `top_p ${p.topP}`,
    p.maxTokens !== undefined && t("inspector.pMaxTokens", { v: p.maxTokens }),
    p.numCtx !== undefined && `num_ctx ${p.numCtx}`,
    p.timeoutSecs !== undefined && t("inspector.pTimeout", { v: p.timeoutSecs }),
    p.reasoning !== undefined && t("inspector.pReasoning", { v: t(`params.reasoningLevel.${p.reasoning}`) }),
    p.tools !== undefined && (p.tools ? t("inspector.pToolsOn") : t("inspector.pToolsOff")),
  ].filter(Boolean);
  return parts.length ? parts.join(", ") : t("inspector.serverValues");
}

/** The skills the agent can load, and those of the project that the user has not decided about. */
function SkillsSection({ session }: { session: Session }) {
  const setView = useUi((s) => s.setView);
  const { data, error } = useRequest(() => ipc.skillsList(session.projectId), [session.projectId, session.status]);
  if (error) return <Section title={t("inspector.skills")}><p className="text-xs text-destructive">{error}</p></Section>;
  if (!data) return null;
  const active = [...data.own, ...data.project].filter((s) => s.on && !s.replaced);
  const waiting = data.project.filter((s) => !s.on && s.problem === null).length;
  if (active.length + waiting === 0) return null;
  return (
    <Section
      title={t("inspector.skills")}
      actions={
        <Button size="xs" variant="outline" onClick={() => setView("skills")}>
          {t("common.open")}
        </Button>
      }
    >
      {active.length > 0 && !hasSkills(session) ? (
        <p className="text-xs text-muted-foreground">{t("inspector.skillsNoTool")}</p>
      ) : (
        <ul className="flex flex-col gap-1 text-xs">
          {active.map((s) => (
            <li key={s.name} className="truncate" title={s.description}>
              <span className="font-mono">{s.name}</span> <span className="text-muted-foreground">{visibleText(s.description)}</span>
            </li>
          ))}
        </ul>
      )}
      {waiting > 0 && <p className="mt-1.5 text-xs text-warn">{t("inspector.skillsWaiting", { count: waiting })}</p>}
    </Section>
  );
}

function ContextTab({ session }: { session: Session }) {
  const project = useCurrentProject();
  const messages = useSessions((s) => s.messages[session.id]) ?? [];
  const models = useProviders((s) => s.models[session.providerId]);
  const destination = useProviders((s) => s.providers.find((p) => p.id === session.providerId)?.baseUrl);
  const summary = useSessions((s) => currentSummary(s.summaries[session.id], destination));
  const runtime = useProviders((s) => s.runtime?.find((r) => r.id === session.providerId));
  const [instr, setInstr] = useState<ProjectInstructions | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    if (!project) return;
    ipc.projectInstructions(project.id).then(setInstr, (e) => setError(errorMessage(e)));
  }, [project]);
  useEffect(load, [load]);
  // In the folder of the project, even if the session works in a copy: it is the one given to the model.
  const edit = async (project: number) => {
    try {
      await editFile({ project, session: null }, await ipc.projectInstructionsCreate(project));
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  const info = models && !models.loading && "data" in models ? models.data.find((m) => m.id === session.model) : undefined;
  const loaded = runtime?.loaded?.find((m) => m.id === session.model);
  // The summary goes with the first message kept, or alone.
  const kept = summary ? messages.filter((m) => m.id > summary.upTo) : messages;
  const sent = kept.reduce((n, m) => {
    if (m.toolCalls.length > 0) return n + 1 + m.toolCalls.length;
    return m.role === "user" || (m.status !== "error" && m.content.trim()) ? n + 1 : n;
  }, summary && kept[0]?.role !== "user" ? 1 : 0);

  return (
    <>
      {session.projectId !== null && (
        <Section
          title={t("inspector.instructions")}
          actions={
            <>
              <Button size="xs" variant="ghost" onClick={load} title={t("inspector.reload")}>
                <RefreshCw />
              </Button>
              {project && (
                <Button size="xs" variant="outline" onClick={() => void edit(project.id)}>
                  {instr?.exists ? t("common.open") : t("common.create")}
                </Button>
              )}
            </>
          }
        >
          {error && <p className="text-xs text-destructive">{error}</p>}
          {instr && (
            <>
              <p className="mb-1.5 font-mono text-[0.6875rem] break-all text-muted-foreground select-text">{instr.path}</p>
              {instr.exists ? (
                <>
                  <pre className="max-h-48 overflow-auto rounded-md bg-accent/40 p-2 font-mono text-[0.6875rem] whitespace-pre-wrap select-text">
                    {instr.content}
                  </pre>
                  {instr.truncated && <p className="mt-1 text-xs text-warn">{t("inspector.truncated")}</p>}
                </>
              ) : (
                <p className="text-xs text-muted-foreground">
                  {t("inspector.noInstructions")}
                </p>
              )}
            </>
          )}
        </Section>
      )}
      <SkillsSection session={session} />
      <Section title={t("inspector.modelContext")}>
        <dl className="grid grid-cols-[7.5rem_1fr] gap-x-3 gap-y-1.5 text-xs">
          <Row label={t("inspector.maximum")}>{info?.contextLength != null ? t("inspector.tokens", { n: formatContext(info.contextLength) }) : NA(t("inspector.maximumUnknown"))}</Row>
          <Row label={t("inspector.loadedWith")}>
            {loaded?.contextLength != null ? t("inspector.tokens", { n: formatContext(loaded.contextLength) }) : NA(t("inspector.loadedUnknown"))}
          </Row>
          <Row label={t("inspector.history")}>{t("inspector.sent", { count: sent })}</Row>
        </dl>
        <p className="mt-2 text-[0.6875rem] text-muted-foreground">
          {t("inspector.notTruncated")}
        </p>
      </Section>
    </>
  );
}

/** The copy of the project the session works in. */
function CopySection({ session, worktree }: { session: Session; worktree: Worktree }) {
  const { setView, setGitSession } = useUi();
  const [failure, setFailure] = useState<string | null>(null);
  const [merging, setMerging] = useState(false);
  const [merged, setMerged] = useState<string | null>(null);
  const { data, error } = useRequest(() => ipc.sessionsWorktree(session.id), [session.id, session.status, merged]);
  return (
    <Section title={t("inspector.copy")}>
      <dl className="grid grid-cols-[7.5rem_1fr] gap-x-3 gap-y-1.5 text-xs">
        <Row label={t("inspector.copyBranch")}><span className="font-mono break-all">{worktree.branch}</span></Row>
        <Row label={t("inspector.copyFolder")}><span className="font-mono break-all">{worktree.path}</span></Row>
        <Row label={t("inspector.copyState")}>
          {error ? (
            <span className="text-destructive">{error}</span>
          ) : !data ? (
            "…"
          ) : data.missing ? (
            <span className="text-destructive">{t("inspector.copyMissing")}</span>
          ) : (
            `${t("inspector.copyChanges", { count: data.changes })} · ${t("inspector.copyCommits", { count: data.commits })}`
          )}
        </Row>
      </dl>
      <div className="mt-2 flex flex-wrap gap-1.5">
        <Button
          size="xs"
          variant="outline"
          onClick={() => {
            setGitSession(session.id);
            setView("git");
          }}
        >
          {t("inspector.copySee")}
        </Button>
        <Button size="xs" variant="outline" onClick={() => ipc.sessionsOpenFolder(session.id).catch((e) => setFailure(errorMessage(e)))}>
          {t("inspector.copyOpen")}
        </Button>
        <Button size="xs" variant="outline" disabled={session.status === "running" || data?.missing} onClick={() => setMerging(true)}>
          {t("inspector.copyBring")}
        </Button>
      </div>
      {merged && <p className="mt-2 text-xs text-ok">{merged}</p>}
      {merging && session.projectId !== null && (
        <MergeDialog
          project={session.projectId}
          sessions={[session.id]}
          title={sessionTitle(session.title)}
          onClose={() => setMerging(false)}
          onDone={setMerged}
        />
      )}
      {failure && <p className="mt-2 text-xs text-destructive">{failure}</p>}
      <p className="mt-2 text-[0.6875rem] text-muted-foreground select-text">{t("inspector.copyMerge")}</p>
    </Section>
  );
}

/** What the side questions and the summaries of the session used, read again when one ends. */
function useSideUses(session: number, status: Session["status"]): SideUse[] {
  const ended = useSide((s) => s.bySession[session]?.questions.filter((q) => q.state === "ended").length ?? 0);
  const [read, setRead] = useState<{ session: number; uses: SideUse[] } | null>(null);
  useEffect(() => {
    let old = false;
    ipc.sideUses(session).then(
      (uses) => !old && setRead({ session, uses }),
      () => {},
    );
    return () => {
      old = true;
    };
  }, [session, ended, status]);
  return read?.session === session ? read.uses : [];
}

function DetailsTab({ session }: { session: Session }) {
  const messages = useSessions((s) => s.messages[session.id]) ?? [];
  const provider = useProviders((s) => s.providers.find((p) => p.id === session.providerId));
  const runtime = useProviders((s) => s.runtime?.find((r) => r.id === session.providerId));
  const last = [...messages].reverse().find((m) => m.role === "assistant" && m.metrics);
  const x = last?.metrics;
  const loaded = runtime?.loaded?.find((m) => m.id === session.model);
  const asides = useSideUses(session.id, session.status);
  const answers = [...messages, ...asides];
  const sum = (k: "promptTokens" | "completionTokens" | "cachedTokens", of: Pick<Message, "metrics">[] = answers) => {
    const vals = of.map((m) => m.metrics?.[k]).filter((v): v is number => typeof v === "number");
    return vals.length ? vals.reduce((a, b) => a + b, 0) : null;
  };
  const cached = sum("cachedTokens");
  const status = useSessionStatus(session);
  const costs = useCosts((s) => s.costs);
  const providers = useProviders((s) => s.providers);
  const spent = costs.enabled ? totalCost(answers, costs.prices, providers) : null;
  const lastCost =
    costs.enabled && x ? answerCost(x, priceOf(costs.prices, last?.model ?? null, providerOf(providers, last?.providerName ?? null))) : null;
  const money = (n: number) => `~${formatCost(n, costs.currency, formatNumber)}`;

  return (
    <>
      <Section title={t("inspector.session")}>
        <dl className="grid grid-cols-[7.5rem_1fr] gap-x-3 gap-y-1.5 text-xs">
          <Row label={t("inspector.agent")}>{answerer(session)}</Row>
          <Row label={t("inspector.model")}>{session.model}</Row>
          <Row label={t("inspector.provider")}>{provider && (session.antigravity || provider.kind === "chatgpt") ? session.providerName : provider ? `${session.providerName} (${provider.kind === "ollama" ? "Ollama" : "OpenAI-compatible"})` : t("inspector.providerDeleted", { name: session.providerName })}</Row>
          <Row label={t("inspector.status")}>{status.label}</Row>
          <Row label={t("inspector.created")}>{relativeTime(session.createdAt)}</Row>
          <Row label={t("inspector.totalTokens")}>
            {t("inspector.inOut", { input: sum("promptTokens") ?? "—", output: sum("completionTokens") ?? "—" })}
          </Row>
          {(["question", "summary"] as const).map((kind) => {
            const uses = asides.filter((a) => a.kind === kind);
            return (
              uses.length > 0 && (
                <Row key={kind} label={t(kind === "question" ? "inspector.sideTokens" : "inspector.summaryTokens")} title={t("inspector.sideTokensHint")}>
                  {t("inspector.inOut", { input: sum("promptTokens", uses) ?? "—", output: sum("completionTokens", uses) ?? "—" })}
                </Row>
              )
            );
          })}
          <Row label={t("inspector.cachedTokens")} title={t("inspector.cachedHint")}>
            {cached === null ? NA(t("inspector.notReturned")) : formatShare(cached, sum("promptTokens"))}
          </Row>
          {spent && (
            <Row label={t("inspector.cost")} title={t("inspector.costHint")}>
              {money(spent.total)}
              {spent.missing > 0 && <span className="text-muted-foreground"> · {t("inspector.costMissing", { count: spent.missing })}</span>}
            </Row>
          )}
        </dl>
      </Section>
      {session.worktree && <CopySection session={session} worktree={session.worktree} />}
      <Section title={t("inspector.lastAnswer")}>
        {!x ? (
          <p className="text-xs text-muted-foreground">{t("inspector.noAnswer")}</p>
        ) : (
          <dl className="grid grid-cols-[7.5rem_1fr] gap-x-3 gap-y-1.5 text-xs">
            <Row label={t("inspector.duration")}>{formatMs(x.totalMs)}</Row>
            <Row label={t("inspector.firstToken")}>{formatMs(x.firstTokenMs)}</Row>
            <Row label={t("inspector.loading")}>{x.loadMs !== null ? formatMs(x.loadMs) : NA(t("inspector.onlyOllama"))}</Row>
            <Row label={t("inspector.inputTokens")}>{x.promptTokens ?? NA(t("inspector.notReturned"))}</Row>
            <Row label={t("inspector.cachedTokens")} title={t("inspector.cachedHint")}>
              {x.cachedTokens === undefined ? NA(t("inspector.notReturned")) : formatShare(x.cachedTokens, x.promptTokens)}
            </Row>
            {x.cacheWriteTokens !== undefined && (
              <Row label={t("inspector.cacheWrites")} title={t("inspector.cacheWritesHint")}>{formatNumber(x.cacheWriteTokens)}</Row>
            )}
            <Row label={t("inspector.outputTokens")}>{x.completionTokens ?? NA(t("inspector.notReturned"))}</Row>
            {costs.enabled && (
              <Row label={t("inspector.cost")} title={t("inspector.costHint")}>
                {lastCost === null ? NA(t("inspector.noPrice")) : money(lastCost)}
              </Row>
            )}
            <Row
              label={t("inspector.speed")}
              title={
                x.throughputSource === "server"
                  ? t("inspector.speedServer")
                  : t("inspector.speedMeasured")
              }
            >
              {x.tokensPerSecond !== null
                ? `${formatNumber(x.tokensPerSecond, 1)} tok/s ${x.throughputSource === "server" ? t("inspector.byServer") : t("inspector.byKryn")}`
                : NA(t("inspector.noTokenCount"))}
            </Row>
            <Row label={t("inspector.finish")}>{x.finishReason ?? "—"}</Row>
            <Row label={t("inspector.parameters")} title={t("inspector.parametersHint")}>
              {describeParams(x.params)}
            </Row>
          </dl>
        )}
      </Section>
      <Section title={t("inspector.memory")}>
        <dl className="grid grid-cols-[7.5rem_1fr] gap-x-3 gap-y-1.5 text-xs">
          <Row label="VRAM">
            {loaded?.vramBytes != null
              ? formatBytes(loaded.vramBytes)
              : NA(loaded ? t("inspector.noVram") : t("inspector.notLoaded"))}
          </Row>
          <Row label="GPU %">{NA(t("inspector.noGpu"))}</Row>
        </dl>
      </Section>
    </>
  );
}

export function Inspector({ session }: { session: Session | null }) {
  const [tab, setTab] = useState<Tab>("context");
  const tabs = session?.antigravity ? AGY_TABS : (Object.keys(TABS) as Tab[]);
  const shown = tabs.includes(tab) ? tab : "context";
  const Content = session?.antigravity && shown === "context" ? AgyContext : TABS[shown];
  return (
    <div className="flex h-full flex-col">
      <div className="flex min-h-11 shrink-0 flex-wrap border-b border-border px-1">
        {tabs.map((id) => (
          <button
            key={id}
            type="button"
            onClick={() => setTab(id)}
            className={cn(
              "shrink-0 border-b-2 px-1.5 py-1.5 text-xs",
              shown === id ? "border-primary text-primary" : "border-transparent text-muted-foreground hover:text-foreground",
            )}
          >
            {t(`inspector.${id}`)}
          </button>
        ))}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {!session ? (
          <p className="p-3 text-xs text-muted-foreground">{t("sessions.noneSelected")}</p>
        ) : (
          <Content key={session.id} session={session} />
        )}
      </div>
    </div>
  );
}
