import { Cpu, ExternalLink, FolderPlus, KeyRound, MessageSquarePlus, RefreshCw, Server, type LucideIcon } from "lucide-react";
import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { StatusPill } from "@/components/ui/status-pill";
import { LOCAL, ONLINE, type Preset } from "@/features/providers/presets";
import { ModelPicker } from "@/features/sessions/ModelPicker";
import { useChatModels, usualModel, useSupportsTools, type ProviderModels } from "@/features/sessions/useChatModels";
import { t } from "@/i18n";
import { errorMessage, ipc, type Project } from "@/lib/ipc";
import { useCurrentProject, useProjects } from "@/stores/projects";
import { useProviders } from "@/stores/providers";
import { useSessions, type LastModel } from "@/stores/sessions";
import { useUi } from "@/stores/ui";
import { endWelcome, proposedModel } from "./first-steps";

const EXAMPLES = ["explain", "bugs", "ideas"] as const;

type Found = Preset["input"] & { models: number };

async function findServers(): Promise<Found[]> {
  const counts = await ipc.providersFind(LOCAL.map((p) => [p.input.kind, p.input.baseUrl]));
  return LOCAL.flatMap((p, i) => (counts[i] == null ? [] : [{ ...p.input, models: counts[i] }]));
}

function Step({ n, icon, title, done, children }: { n: number; icon: LucideIcon; title: string; done?: boolean; children: ReactNode }) {
  return (
    <SectionCard icon={icon} title={`${n}. ${title}`} actions={done && <StatusPill tone="ok" label={t("welcome.done")} />}>
      <div className="flex flex-col items-start gap-3 px-3 py-3">{children}</div>
    </SectionCard>
  );
}

function Site({ url, children }: { url: string; children: ReactNode }) {
  return (
    <Button size="sm" variant="outline" title={url} onClick={() => void ipc.openExternal(url).catch(() => undefined)}>
      <ExternalLink /> {children}
    </Button>
  );
}

/** Name of a provider known only by its address. A wrong address is refused when it is saved. */
const hostOf = (address: string) => (URL.canParse(address) && new URL(address).host) || address;

function OnlineForm() {
  const { providers, save, setSecret } = useProviders();
  const [preset, setPreset] = useState<Preset | null>(null);
  const [address, setAddress] = useState("");
  /** Provider made from an address typed here: correcting it does not make another one. */
  const [made, setMade] = useState<number | null>(null);
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const other = preset?.label === null;
  const typed = address.trim().replace(/\/+$/, "");

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!preset) return;
    setBusy(true);
    try {
      const wanted = other ? { ...preset.input, name: hostOf(typed), baseUrl: typed } : preset.input;
      const known = providers.find((p) => p.baseUrl === wanted.baseUrl);
      const input = known ? { kind: known.kind, name: known.name, baseUrl: known.baseUrl, maxParallel: known.maxParallel } : { ...wanted, maxParallel: null };
      // Turned on after the key is stored: nothing is asked without it.
      const corrected = other && providers.some((p) => p.id === made) ? made : null;
      const saved = known ?? (await save({ ...input, id: corrected, enabled: false }));
      if (other && !known) setMade(saved.id);
      if (key.trim()) await setSecret(saved.id, key);
      if (!saved.enabled || !key.trim()) await save({ ...input, id: saved.id, enabled: true });
      setKey("");
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    }
    setBusy(false);
  };

  return (
    <>
      <div className="flex flex-wrap gap-1.5">
        {ONLINE.map((p) => (
          <Button
            key={p.label}
            size="sm"
            variant="outline"
            aria-pressed={preset === p}
            className={preset === p ? "border-primary text-primary dark:border-primary" : undefined}
            onClick={() => {
              // A key typed for one is never given to another.
              setPreset(p);
              setKey("");
              setError(null);
            }}
          >
            {p.label ?? t("welcome.otherOne")}
          </Button>
        ))}
      </div>
      {preset && (
        <form onSubmit={(e) => void submit(e)} className="flex w-full max-w-[32.5rem] flex-col gap-2">
          {other && (
            <Input
              autoFocus
              aria-label={t("providers.address")}
              placeholder="https://api.example.com/v1"
              value={address}
              onChange={(e) => setAddress(e.target.value)}
              className="font-mono text-xs select-text"
            />
          )}
          <div className="flex gap-2">
            <Input
              key={preset.label}
              type="password"
              autoComplete="off"
              autoFocus={!other}
              aria-label={t("providers.apiKey")}
              placeholder={other ? t("welcome.keyIfAny") : t("welcome.key", { name: preset.label })}
              value={key}
              onChange={(e) => setKey(e.target.value)}
              className="select-text"
            />
            <Button type="submit" disabled={busy || !(other ? typed : key.trim())}>
              {other ? <Server /> : <KeyRound />} {other ? t("welcome.useAddress") : t("welcome.use", { name: preset.label })}
            </Button>
          </div>
          <p className="text-xs text-muted-foreground">
            {other ? t("welcome.otherHint") : `${t("welcome.keyHint", { name: preset.label })} ${t("providers.keyOfficial")}`}
          </p>
        </form>
      )}
      {error && <p className="text-xs text-destructive select-text">{error}</p>}
    </>
  );
}

function ModelStep({ groups }: { groups: ProviderModels[] }) {
  const { providers, save, loadModels } = useProviders();
  const setView = useUi((s) => s.setView);
  /** `null`: being looked for. */
  const [found, setFound] = useState<Found[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const ready = groups.filter((g) => g.models && g.models.length > 0);

  const look = async () => {
    setFound(null);
    for (const g of groups) if (g.models?.length === 0) void loadModels(g.provider.id);
    setFound(await findServers().catch(() => []));
  };
  useEffect(() => void look(), []);

  const use = async (f: Found) => {
    const known = providers.find((p) => p.baseUrl === f.baseUrl);
    try {
      await save({ id: known?.id ?? null, kind: f.kind, name: known?.name ?? f.name, baseUrl: f.baseUrl, enabled: true, maxParallel: known?.maxParallel ?? null });
      setError(null);
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  if (ready.length > 0)
    return (
      <Step n={1} icon={Cpu} title={t("welcome.model")} done>
        <ul>
          {ready.map((g) => (
            <li key={g.provider.id}>
              <span className="font-medium">{g.provider.name}</span>{" "}
              <span className="text-xs text-muted-foreground">{t("providers.modelCount", { count: g.models?.length ?? 0 })}</span>
            </li>
          ))}
        </ul>
      </Step>
    );

  const heading = "text-xs font-medium text-muted-foreground";
  return (
    <Step n={1} icon={Cpu} title={t("welcome.model")}>
      <p>{t("welcome.modelText")}</p>
      {groups.map((g) => (
        <p key={g.provider.id} className="text-xs select-text">
          <span className="font-medium">{g.provider.name}</span>{" "}
          {g.models === null ? (
            <span className="text-muted-foreground">{t("dashboard.asking")}</span>
          ) : (
            <span className="text-destructive">{g.error ?? t("welcome.noModel", { name: g.provider.name })}</span>
          )}
        </p>
      ))}

      <h3 className={heading}>{t("welcome.here")}</h3>
      {found === null && <p className="text-muted-foreground">{t("welcome.looking")}</p>}
      {found?.map((f) => (
        <div key={f.baseUrl} className="flex w-full flex-wrap items-center gap-x-3 gap-y-1.5">
          <span className="font-medium">{f.name}</span>
          <span className="font-mono text-xs text-muted-foreground">{f.baseUrl}</span>
          {f.models > 0 ? (
            <>
              <span className="text-xs text-muted-foreground">{t("providers.modelCount", { count: f.models })}</span>
              <Button size="sm" onClick={() => void use(f)}>
                {t("welcome.use", { name: f.name })}
              </Button>
            </>
          ) : (
            <span className="w-full text-xs text-warn">{t("welcome.noModel", { name: f.name })}</span>
          )}
        </div>
      ))}
      {found?.length === 0 && <p className="text-muted-foreground">{t("welcome.none")}</p>}
      {found !== null && (
        <div className="flex flex-wrap gap-2">
          <Button size="sm" variant="outline" onClick={() => void look()}>
            <RefreshCw /> {t("welcome.lookAgain")}
          </Button>
          {found.length === 0 && (
            <>
              <Site url="https://ollama.com/download">{t("welcome.get", { name: "Ollama" })}</Site>
              <Site url="https://lmstudio.ai/download">{t("welcome.get", { name: "LM Studio" })}</Site>
            </>
          )}
          {found.some((f) => f.kind === "ollama" && f.models === 0) && <Site url="https://ollama.com/search?c=tools">{t("welcome.ollamaModels")}</Site>}
        </div>
      )}
      {error && <p className="text-xs text-destructive select-text">{error}</p>}

      <h3 className={heading}>{t("welcome.online")}</h3>
      <OnlineForm />

      <button type="button" className="text-xs text-primary hover:underline" onClick={() => setView("providers")}>
        {t("welcome.other")}
      </button>
    </Step>
  );
}

/** `alone`: the user goes on without a folder. */
function ProjectStep({ project, alone, onAlone }: { project: Project | null; alone: boolean; onAlone(): void }) {
  const { projects, pickAndAdd, open, error } = useProjects();
  const git = useProjects((s) => (project ? s.git[project.id] : undefined));
  const state = git && !git.loading && "status" in git ? git.status.state : null;
  const pick = async () => {
    const added = await pickAndAdd();
    if (added) await open(added.id);
  };
  return (
    <Step n={2} icon={FolderPlus} title={t("welcome.project")} done={project !== null || alone}>
      {project ? (
        <p>
          <span className="font-medium">{project.name}</span>{" "}
          <span className="font-mono text-xs break-all text-muted-foreground select-text">{project.path}</span>
        </p>
      ) : (
        <p>{t(alone ? "welcome.withoutFolderText" : "welcome.projectText")}</p>
      )}
      {state === "notARepo" && <p className="text-xs text-muted-foreground">{t("welcome.noRepository")}</p>}
      {state === "unavailable" && (
        <>
          <p className="text-xs text-warn">{t("welcome.noGit")}</p>
          <Site url="https://git-scm.com/downloads/win">{t("welcome.get", { name: "Git" })}</Site>
        </>
      )}
      <div className="flex flex-wrap gap-2">
        <Button size="sm" variant={project || alone ? "outline" : "default"} onClick={() => void pick()}>
          <FolderPlus /> {t(project ? "welcome.anotherFolder" : "welcome.folder")}
        </Button>
        {!project &&
          projects.slice(0, 5).map((p) => (
            <Button key={p.id} size="sm" variant="outline" title={p.path} onClick={() => void open(p.id)}>
              {p.name}
            </Button>
          ))}
        {!project && !alone && (
          <Button size="sm" variant="ghost" onClick={onAlone}>
            {t("welcome.withoutFolder")}
          </Button>
        )}
      </div>
      {error && <p className="text-xs text-destructive select-text">{error}</p>}
    </Step>
  );
}

function FirstRequest({ groups, alone }: { groups: ProviderModels[]; alone: boolean }) {
  const { create, send, giveBack } = useSessions();
  const setView = useUi((s) => s.setView);
  const [text, setText] = useState("");
  const [picked, setPicked] = useState<LastModel | null>(null);
  const [usual] = useState(() => usualModel()?.model ?? null);
  const [busy, setBusy] = useState(false);
  const choice = picked ?? proposedModel(groups, usual);
  const tools = useSupportsTools(choice?.providerId ?? 0, choice?.model ?? "");
  const error = useSessions((s) => (s.error?.sessionId === null ? s.error.text : null));

  const start = async () => {
    if (!choice || !text.trim() || busy) return;
    setBusy(true);
    const made = await create(choice.providerId, choice.model, null, false);
    if (!made) return setBusy(false);
    setView("sessions");
    endWelcome();
    // Refused: it is not lost, it goes to the box of the session.
    if (!(await send(made.id, text, []))) giveBack(made.id, text);
  };

  return (
    <>
      {!alone && <p>{t("welcome.requestText")}</p>}
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-xs text-muted-foreground">{t("chat.model")}</span>
        <ModelPicker value={choice} onChange={setPicked} className="h-8 max-w-[26.25rem] text-[0.8125rem]" />
      </div>
      {!alone && choice && tools !== true && <p className="text-xs text-warn">{t(tools === false ? "welcome.noTools" : "welcome.toolsUnknown")}</p>}
      {/* They are about the files of the project. */}
      {!alone && (
        <div className="flex flex-wrap gap-1.5">
          {EXAMPLES.map((x) => (
            <Button key={x} size="sm" variant="outline" className="h-auto min-h-7 text-left whitespace-normal" onClick={() => setText(t(`welcome.examples.${x}`))}>
              {t(`welcome.examples.${x}`)}
            </Button>
          ))}
        </div>
      )}
      <textarea
        value={text}
        rows={3}
        aria-label={t("welcome.request")}
        placeholder={t("chat.placeholderShort")}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            void start();
          }
        }}
        className="block w-full resize-y rounded-lg border border-input bg-input/20 px-3 py-2 outline-none select-text placeholder:text-muted-foreground focus-visible:border-ring"
      />
      <Button disabled={!choice || !text.trim() || busy} onClick={() => void start()}>
        <MessageSquarePlus /> {t("welcome.start")}
      </Button>
      {error && <p className="text-xs text-destructive select-text">{error}</p>}
    </>
  );
}

/** First steps of a new user, instead of the Dashboard: a model, a folder, a first request. */
export function Welcome() {
  const groups = useChatModels();
  const project = useCurrentProject();
  const loadProject = useSessions((s) => s.loadProject);
  const id = project?.id ?? null;
  const started = useSessions((s) => s.projectId === id && s.sessions.length > 0);
  const [alone, setAlone] = useState(false);

  useEffect(() => void loadProject(id), [id, loadProject]);
  // A session was already made, here or from its own screen.
  useEffect(() => {
    if (started) endWelcome();
  }, [started]);

  return (
    <div className="mx-auto flex max-w-[47.5rem] flex-col gap-4 p-6">
      <div className="flex items-start gap-4">
        <div>
          <h1 className="text-lg font-semibold">{t("welcome.title")}</h1>
          <p className="text-muted-foreground">{t("welcome.intro")}</p>
        </div>
        <Button size="sm" variant="ghost" className="ml-auto" onClick={endWelcome}>
          {t("welcome.skip")}
        </Button>
      </div>
      <ModelStep groups={groups} />
      <ProjectStep project={project} alone={alone} onAlone={() => setAlone(true)} />
      <Step n={3} icon={MessageSquarePlus} title={t("welcome.request")}>
        {(project || alone) && groups.some((g) => g.models && g.models.length > 0) ? (
          <FirstRequest groups={groups} alone={!project} />
        ) : (
          <p className="text-muted-foreground">{t("welcome.requestLater")}</p>
        )}
      </Step>
    </div>
  );
}
