import { FileText, RefreshCw } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { formatNumber, t } from "@/i18n";
import { formatBytes, formatContext, formatShare, relativeTime } from "@/lib/format";
import { errorMessage, ipc, type ModelParams, type ProjectInstructions, type Session } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useCurrentProject, useProjects } from "@/stores/projects";
import { useProviders } from "@/stores/providers";
import { useSessions } from "@/stores/sessions";
import { formatMs, sessionStatus } from "./Conversation";
import { useSupportsTools } from "./useChatModels";

type Tab = "context" | "details";

function describeParams(p: ModelParams | undefined): string {
  if (!p) return t("inspector.serverValues");
  const parts = [
    p.temperature !== undefined && t("inspector.pTemperature", { v: p.temperature }),
    p.topP !== undefined && `top_p ${p.topP}`,
    p.maxTokens !== undefined && t("inspector.pMaxTokens", { v: p.maxTokens }),
    p.numCtx !== undefined && `num_ctx ${p.numCtx}`,
    p.timeoutSecs !== undefined && t("inspector.pTimeout", { v: p.timeoutSecs }),
    p.tools !== undefined && (p.tools ? t("inspector.pToolsOn") : t("inspector.pToolsOff")),
  ].filter(Boolean);
  return parts.length ? parts.join(", ") : t("inspector.serverValues");
}

function Row({ label, children, title }: { label: string; children: React.ReactNode; title?: string }) {
  return (
    <>
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="min-w-0 break-words select-text" title={title}>
        {children}
      </dd>
    </>
  );
}

const NA = (why: string) => (
  <span className="text-muted-foreground" title={why}>
    {t("inspector.na")}
  </span>
);

function Section({ title, children, actions }: { title: string; children: React.ReactNode; actions?: React.ReactNode }) {
  return (
    <section className="border-b border-border px-3 py-3">
      <div className="mb-2 flex items-center gap-2">
        <h3 className="text-[11px] font-medium tracking-wide text-muted-foreground uppercase">{title}</h3>
        {actions && <div className="ml-auto flex gap-1">{actions}</div>}
      </div>
      {children}
    </section>
  );
}

function ContextTab({ session }: { session: Session }) {
  const project = useCurrentProject();
  const messages = useSessions((s) => s.messages[session.id]) ?? [];
  const models = useProviders((s) => s.models[session.providerId]);
  const runtime = useProviders((s) => s.runtime?.find((r) => r.id === session.providerId));
  const [instr, setInstr] = useState<ProjectInstructions | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    if (!project) return;
    ipc.projectInstructions(project.id).then(setInstr, (e) => setError(errorMessage(e)));
  }, [project]);
  useEffect(load, [load]);

  const info = models && !models.loading && "data" in models ? models.data.find((m) => m.id === session.model) : undefined;
  const loaded = runtime?.loaded?.find((m) => m.id === session.model);
  const attachments = messages.flatMap((m) => m.attachments);
  const sent = messages.reduce((n, m) => {
    if (m.toolCalls.length > 0) return n + 1 + m.toolCalls.length;
    return m.role === "user" || (m.status !== "error" && m.content.trim()) ? n + 1 : n;
  }, 0);

  return (
    <>
      <Section
        title={t("inspector.instructions")}
        actions={
          <>
            <Button size="xs" variant="ghost" onClick={load} title={t("inspector.reload")}>
              <RefreshCw />
            </Button>
            {project && (
              <Button
                size="xs"
                variant="outline"
                onClick={() => ipc.projectInstructionsEdit(project.id).then(setInstr, (e) => setError(errorMessage(e)))}
              >
                {instr?.exists ? t("common.open") : t("common.create")}
              </Button>
            )}
          </>
        }
      >
        {error && <p className="text-xs text-destructive">{error}</p>}
        {instr && (
          <>
            <p className="mb-1.5 font-mono text-[11px] break-all text-muted-foreground select-text">{instr.path}</p>
            {instr.exists ? (
              <>
                <pre className="max-h-48 overflow-auto rounded-md bg-accent/40 p-2 font-mono text-[11px] whitespace-pre-wrap select-text">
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
      <Section title={t("inspector.attachments", { n: attachments.length })}>
        {attachments.length === 0 ? (
          <p className="text-xs text-muted-foreground">{t("inspector.noAttachment")}</p>
        ) : (
          <ul className="flex flex-col gap-1 text-xs">
            {attachments.map((a, i) => (
              <li key={`${a.path}-${i}`} className="flex items-center gap-1.5" title={a.path}>
                <FileText className="size-3.5 shrink-0 text-muted-foreground" />
                <span className="truncate">{a.name}</span>
                <span className="ml-auto shrink-0 text-muted-foreground">{formatBytes(a.size)}</span>
              </li>
            ))}
          </ul>
        )}
      </Section>
      <Section title={t("inspector.modelContext")}>
        <dl className="grid grid-cols-[120px_1fr] gap-x-3 gap-y-1.5 text-xs">
          <Row label={t("inspector.maximum")}>{info?.contextLength != null ? t("inspector.tokens", { n: formatContext(info.contextLength) }) : NA(t("inspector.maximumUnknown"))}</Row>
          <Row label={t("inspector.loadedWith")}>
            {loaded?.contextLength != null ? t("inspector.tokens", { n: formatContext(loaded.contextLength) }) : NA(t("inspector.loadedUnknown"))}
          </Row>
          <Row label={t("inspector.history")}>{t("inspector.sent", { count: sent })}</Row>
        </dl>
        <p className="mt-2 text-[11px] text-muted-foreground">
          {t("inspector.notTruncated")}
        </p>
      </Section>
    </>
  );
}

/** `tools::offered` of the core, for the level of the session. */
const toolNames = (level: Session["permissionLevel"], inRepository: boolean) =>
  [
    "list_dir, read_file, search_code",
    inRepository && "git_diff",
    level !== "readonly" && "edit_file, write_file, run_command",
    level !== "readonly" && inRepository && "git_commit",
  ]
    .filter(Boolean)
    .join(", ");

function DetailsTab({ session }: { session: Session }) {
  const messages = useSessions((s) => s.messages[session.id]) ?? [];
  const provider = useProviders((s) => s.providers.find((p) => p.id === session.providerId));
  const runtime = useProviders((s) => s.runtime?.find((r) => r.id === session.providerId));
  const tools = useSupportsTools(session.providerId, session.model);
  const last = [...messages].reverse().find((m) => m.role === "assistant" && m.metrics);
  const x = last?.metrics;
  const loaded = runtime?.loaded?.find((m) => m.id === session.model);
  const inRepository = useProjects((s) => {
    const git = s.git[session.projectId];
    return git !== undefined && !git.loading && "status" in git && git.status.state === "repo";
  });
  const sum = (k: "promptTokens" | "completionTokens" | "cachedTokens") => {
    const vals = messages.map((m) => m.metrics?.[k]).filter((v): v is number => typeof v === "number");
    return vals.length ? vals.reduce((a, b) => a + b, 0) : null;
  };
  const cached = sum("cachedTokens");

  return (
    <>
      <Section title={t("inspector.session")}>
        <dl className="grid grid-cols-[120px_1fr] gap-x-3 gap-y-1.5 text-xs">
          <Row label={t("inspector.agent")}>Assistant</Row>
          <Row label={t("inspector.tools")}>
            {tools ? toolNames(session.permissionLevel, inRepository) : tools === false ? t("inspector.toolsIncompatible") : t("inspector.toolsUndeclared")}
          </Row>
          <Row label={t("inspector.model")}>{session.model}</Row>
          <Row label={t("inspector.provider")}>{provider ? `${session.providerName} (${provider.kind === "ollama" ? "Ollama" : "OpenAI-compatible"})` : t("inspector.providerDeleted", { name: session.providerName })}</Row>
          <Row label={t("inspector.status")}>{sessionStatus(session).label}</Row>
          <Row label={t("inspector.created")}>{relativeTime(session.createdAt)}</Row>
          <Row label={t("inspector.totalTokens")}>
            {t("inspector.inOut", { input: sum("promptTokens") ?? "—", output: sum("completionTokens") ?? "—" })}
          </Row>
          <Row label={t("inspector.cachedTokens")} title={t("inspector.cachedHint")}>
            {cached === null ? NA(t("inspector.notReturned")) : formatShare(cached, sum("promptTokens"))}
          </Row>
        </dl>
      </Section>
      <Section title={t("inspector.lastAnswer")}>
        {!x ? (
          <p className="text-xs text-muted-foreground">{t("inspector.noAnswer")}</p>
        ) : (
          <dl className="grid grid-cols-[120px_1fr] gap-x-3 gap-y-1.5 text-xs">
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
            <Row
              label={t("inspector.speed")}
              title={
                x.throughputSource === "server"
                  ? t("inspector.speedServer")
                  : t("inspector.speedMeasured")
              }
            >
              {x.tokensPerSecond !== null
                ? `${formatNumber(x.tokensPerSecond, 1)} tok/s ${x.throughputSource === "server" ? t("inspector.byServer") : t("inspector.byLocalPilot")}`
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
        <dl className="grid grid-cols-[120px_1fr] gap-x-3 gap-y-1.5 text-xs">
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
  return (
    <div className="flex h-full flex-col">
      <div className="flex h-11 shrink-0 items-center gap-1 border-b border-border px-2">
        {(["context", "details"] as const).map((id) => (
          <button
            key={id}
            type="button"
            onClick={() => setTab(id)}
            className={cn(
              "rounded-md px-2.5 py-1 text-xs",
              tab === id ? "bg-primary/12 text-primary" : "text-muted-foreground hover:text-foreground",
            )}
          >
            {t(`inspector.${id}`)}
          </button>
        ))}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {!session ? (
          <p className="p-3 text-xs text-muted-foreground">{t("sessions.noneSelected")}</p>
        ) : tab === "context" ? (
          <ContextTab session={session} />
        ) : (
          <DetailsTab session={session} />
        )}
      </div>
    </div>
  );
}
