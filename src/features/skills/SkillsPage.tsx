import { FileText, FolderGit2, FolderOpen, GraduationCap, RefreshCw, ShieldAlert, UserRound } from "lucide-react";
import { useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Button } from "@/components/ui/button";
import { StatusPill, type StatusTone } from "@/components/ui/status-pill";
import { Switch } from "@/components/ui/switch";
import { useRequest } from "@/features/git/files";
import { formatNumber, t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { formatBytes } from "@/lib/format";
import { errorMessage, ipc, type SkillInfo } from "@/lib/ipc";
import { listTokens } from "@/lib/skills";
import { visibleLines, visibleText } from "@/lib/tool-calls";
import { cn } from "@/lib/utils";
import { useCurrentProject } from "@/stores/projects";

/** `project`: `null` for a skill of the user. */
interface Place {
  project: number | null;
  folder: string;
}

function stateOf(s: SkillInfo, project: number | null): { tone: StatusTone; label: string; title?: string } {
  if (s.replaced) return { tone: "warn", label: t("skills.replaced"), title: t("skills.replacedHint") };
  if (project === null) return s.on ? { tone: "ok", label: t("skills.on") } : { tone: "idle", label: t("skills.off") };
  if (s.problem !== null) return { tone: "error", label: t("skills.blocked") };
  if (s.changed) return { tone: "warn", label: t("skills.changed") };
  return s.on ? { tone: "ok", label: t("skills.approved") } : { tone: "warn", label: t("skills.waiting") };
}

function SkillDetail({ skill, project, epoch, act }: { skill: SkillInfo; project: number | null; epoch: number; act(request: Promise<void>): void }) {
  const { data, error } = useRequest(() => ipc.skillsShow(project, skill.folder), [project, skill.folder, epoch]);
  const state = stateOf(skill, project);
  const fingerprint = data?.fingerprint ?? null;
  return (
    <SectionCard
      icon={GraduationCap}
      title={skill.name}
      actions={
        <>
          {skill.manual && <StatusPill tone="idle" label={t("skills.manual")} title={t("skills.manualHint")} />}
          <StatusPill {...state} />
          <Button size="sm" variant="ghost" onClick={() => act(ipc.skillsOpenFolder(project, skill.folder))}>
            <FolderOpen /> {t("skills.openFolder")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-2.5 px-3 py-3">
        <p className="select-text">{visibleText(skill.description)}</p>
        <p className={cn("flex items-start gap-2 text-xs", project !== null && !skill.on ? "text-warn" : "text-muted-foreground")}>
          {project !== null && !skill.on && <ShieldAlert className="size-4 shrink-0" />}
          {t(project === null ? "skills.ownHint" : skill.changed ? "skills.changedHint" : skill.on ? "skills.approvedHint" : "skills.projectHint")}
        </p>
        {skill.manual && <p className="text-xs text-muted-foreground">{t("skills.manualHint")}</p>}
        {skill.replaced && <p className="text-xs text-warn">{t("skills.replacedHint")}</p>}
        {skill.problem !== null && <p className="text-destructive select-text">{translateMessage(skill.problem)}</p>}
        {error && <p className="text-destructive select-text">{error}</p>}
        {data && (
          <>
            <p className="font-mono text-[0.6875rem] break-all text-muted-foreground select-text">{visibleText(data.path)}</p>
            <pre
              tabIndex={0}
              aria-label={t("skills.content", { name: skill.name })}
              className="max-h-[50vh] overflow-auto rounded-md border border-border bg-background/60 px-2.5 py-1.5 font-mono text-[0.6875rem] whitespace-pre-wrap select-text"
            >
              {visibleLines(data.text)}
            </pre>
            {data.files.length > 0 && (
              <details className="text-xs" open={project !== null && !skill.on}>
                <summary className="cursor-default text-muted-foreground">
                  {t("skills.files", { n: data.more ? `${formatNumber(data.files.length)}+` : formatNumber(data.files.length) })}
                </summary>
                <ul className="mt-1.5 flex max-h-40 flex-col gap-1 overflow-auto">
                  {data.files.map((f) => (
                    <li key={f.path} className="flex items-center gap-1.5">
                      <FileText className="size-3.5 shrink-0 text-muted-foreground" />
                      <span className="min-w-0 truncate font-mono select-text" title={f.path}>{visibleText(f.path)}</span>
                      <span className="ml-auto shrink-0 pr-2 text-muted-foreground">{formatBytes(f.size)}</span>
                    </li>
                  ))}
                </ul>
              </details>
            )}
            {project !== null && !skill.on && fingerprint !== null && (
              <Button size="sm" className="self-start" onClick={() => act(ipc.skillsApprove(project, skill.folder, fingerprint))}>
                {t("skills.approve")}
              </Button>
            )}
          </>
        )}
        {project !== null && (skill.on || skill.changed) && (
          <Button size="sm" variant="outline" className="self-start" onClick={() => act(ipc.skillsRevoke(project, skill.folder))}>
            {t("skills.revoke")}
          </Button>
        )}
      </div>
    </SectionCard>
  );
}

export function SkillsPage() {
  const current = useCurrentProject();
  const [epoch, setEpoch] = useState(0);
  const [selected, setSelected] = useState<Place | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const { data, error } = useRequest(() => ipc.skillsList(current?.id ?? null), [current?.id, epoch]);
  const reload = () => setEpoch((e) => e + 1);
  const act = (request: Promise<void>) =>
    void request.then(
      () => {
        setFailure(null);
        reload();
      },
      (e) => {
        setFailure(errorMessage(e));
        reload();
      },
    );

  const lists: [number | null, SkillInfo[]][] = data ? [[null, data.own], ...(current ? [[current.id, data.project] as [number, SkillInfo[]]] : [])] : [];
  const shown = lists.find(([p]) => p === selected?.project)?.[1].find((s) => s.folder === selected?.folder);
  const active = lists.flatMap(([, l]) => l).filter((s) => s.on && !s.replaced);

  return (
    <div className="grid grid-cols-[18.75rem_minmax(0,1fr)] items-start gap-4 p-4">
      <div className="flex flex-col gap-4">
        {lists.map(([project, skills]) => (
          <SectionCard
            key={String(project)}
            icon={project === null ? UserRound : FolderGit2}
            title={project === null ? t("skills.own") : t("skills.project", { name: current?.name })}
            actions={
              project === null && (
                <Button size="xs" variant="ghost" title={t("common.refresh")} onClick={reload}>
                  <RefreshCw />
                </Button>
              )
            }
          >
            {skills.length === 0 ? (
              <p className="px-3 py-3 text-muted-foreground">{t(project === null ? "skills.none" : "skills.noneProject")}</p>
            ) : (
              <ul className="py-1">
                {skills.map((s) => (
                  <li
                    key={s.folder}
                    className={cn("flex items-center gap-2 pr-3 hover:bg-accent/60", shown === s && "bg-primary/10")}
                  >
                    <button
                      type="button"
                      aria-current={shown === s}
                      onClick={() => setSelected({ project, folder: s.folder })}
                      className={cn("flex min-w-0 flex-1 flex-col px-3 py-1.5 text-left", !s.on && "text-muted-foreground")}
                    >
                      <span className="truncate font-medium">{s.name}</span>
                      <span className="truncate font-mono text-[0.6875rem] text-muted-foreground" title={s.folder}>{visibleText(s.folder)}</span>
                    </button>
                    {project === null ? (
                      <Switch
                        checked={s.on}
                        label={t(s.on ? "skills.turnOff" : "skills.turnOn", { name: s.name })}
                        onChange={(on) => act(ipc.skillsEnable(s.folder, on))}
                      />
                    ) : (
                      <StatusPill {...stateOf(s, project)} className="shrink-0" />
                    )}
                  </li>
                ))}
              </ul>
            )}
          </SectionCard>
        ))}
        {(error || failure) && <p className="px-1 text-destructive select-text">{error ?? failure}</p>}
        {data?.skipped.map((s) => (
          <p key={s} className="px-1 text-xs break-words text-warn select-text">{t("slash.skipped", { reason: translateMessage(s) })}</p>
        ))}
        {data && (
          <p className="px-1 text-xs text-muted-foreground">
            {active.length === 0 ? t("skills.noneOn") : t("skills.cost", { n: formatNumber(listTokens(active)) })}
          </p>
        )}
      </div>
      {shown && selected ? (
        <SkillDetail key={`${selected.project} ${selected.folder}`} skill={shown} project={selected.project} epoch={epoch} act={act} />
      ) : (
        <SectionCard icon={GraduationCap} title={t("nav.skills")}>
          <div className="flex flex-col gap-2 px-3 py-3 text-muted-foreground">
            <p>{t("skills.about")}</p>
            <p>{t("skills.where")}</p>
            <p>{t("skills.agents")}</p>
          </div>
        </SectionCard>
      )}
    </div>
  );
}
