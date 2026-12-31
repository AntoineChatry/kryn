import { Bot, Copy, Plus, RotateCcw, Trash2, UsersRound, Waypoints, X } from "lucide-react";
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
import { Input } from "@/components/ui/input";
import { ModelPicker } from "@/features/sessions/ModelPicker";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { agentModel } from "@/lib/agent-model";
import { errorMessage, ipc, type Agent, type AgentSpec } from "@/lib/ipc";
import { KEYS, settings } from "@/lib/settings";
import { cn } from "@/lib/utils";
import { ASK_AGENT, isExternal, SEARCH_WEB, visibleLines, visibleText } from "@/lib/tool-calls";
import { useAgents } from "@/stores/agents";
import { useMcp } from "@/stores/mcp";
import { agentColor, agentDescription, AgentTile, roleColor, ROLES } from "./identity";
import { LookPicker } from "./LookPicker";
import { RoutingCard } from "./RoutingCard";

const label = "text-muted-foreground";
const chosen = "bg-primary/12 text-primary hover:bg-primary/18 hover:text-primary";

const EMPTY: AgentSpec = {
  name: "",
  role: "custom",
  description: "",
  systemPrompt: "",
  providerId: null,
  model: null,
  tools: ["list_dir", "read_file", "search_code"],
  permissionLevel: "confirm",
  icon: null,
  color: null,
  image: null,
};

const specOf = ({ id: _id, preset: _preset, ...spec }: Agent): AgentSpec => spec;

function AgentCard({
  agent,
  selected,
  unsaved,
  onSelect,
}: {
  agent: Agent;
  selected: boolean;
  unsaved: boolean;
  onSelect(): void;
}) {
  const model = agentModel(agent, useAgents((s) => s.routes));
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onSelect}
      style={{ borderColor: agentColor(agent.role, agent) }}
      className={cn("flex gap-3 rounded-lg border bg-card/40 p-3 text-left hover:bg-accent/60", selected && "bg-accent")}
    >
      <AgentTile role={agent.role} look={agent} />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate font-medium">{agent.name}</span>
        <span className="truncate text-xs text-muted-foreground">{model?.model.model ?? t("agents.anyModel")}</span>
        {unsaved && <span className="text-xs text-warn">{t("agents.unsaved")}</span>}
        <span className="mt-1.5 line-clamp-2 text-xs text-muted-foreground">{agentDescription(agent)}</span>
      </span>
    </button>
  );
}

/** Tools of the MCP servers, ticked one by one: `external` holds `server__tool` names. */
function ExternalTools({ external, onChange }: { external: string[]; onChange(names: string[]): void }) {
  const servers = useMcp((s) => s.servers);
  const setExternal = onChange;
  return (
    <div className="flex flex-col gap-2">
      {servers.map((s) => {
        const own = external.filter((n) => n.startsWith(`${s.name}__`));
        const offered = s.tools.filter((tool) => tool.usable);
        const gone = own.filter((n) => !offered.some((tool) => tool.name === n));
        return (
          <details key={s.id} className="rounded-md border border-border">
            <summary className="flex items-center gap-2 px-2 py-1.5">
              <span className="font-medium">{s.name}</span>
              <span className="text-xs text-muted-foreground">
                {t("agents.externalCount", { count: own.length, total: offered.length })}
                {!s.enabled && ` · ${t("agents.externalOff")}`}
              </span>
            </summary>
            <div className="flex flex-col gap-1.5 border-t border-border px-2 py-2">
              <div className="flex gap-1">
                <Button type="button" size="xs" variant="outline" onClick={() => setExternal([...external, ...offered.map((x) => x.name)])}>
                  {t("agents.externalAll")}
                </Button>
                <Button type="button" size="xs" variant="outline" onClick={() => setExternal(external.filter((n) => !own.includes(n)))}>
                  {t("agents.externalNone")}
                </Button>
              </div>
              {[...offered, ...gone.map((name) => ({ name, original: name.slice(s.name.length + 2), description: t("agents.externalGone") }))].map((tool) => (
                <label key={tool.name} className="flex items-baseline gap-2">
                  <input
                    type="checkbox"
                    checked={own.includes(tool.name)}
                    onChange={(e) =>
                      setExternal(e.target.checked ? [...external, tool.name] : external.filter((n) => n !== tool.name))
                    }
                    className="translate-y-0.5 accent-primary"
                  />
                  <span className="w-52 shrink-0 font-mono text-xs break-all">{visibleText(tool.original)}</span>
                  <span className="line-clamp-2 text-xs text-muted-foreground" title={visibleLines(tool.description)}>
                    {visibleText(tool.description.replace(/\s+/g, " "))}
                  </span>
                </label>
              ))}
            </div>
          </details>
        );
      })}
      <span className="text-xs text-muted-foreground">{t("agents.externalHint")}</span>
    </div>
  );
}

/** `agent`: `null` for a new one. */
function AgentForm({
  agent,
  onSaved,
  onDuplicate,
  onClosed,
}: {
  agent: Agent | null;
  onSaved(a: Agent): void;
  onDuplicate(spec: AgentSpec): void;
  /** Deleted, or not created. */
  onClosed(): void;
}) {
  const { tools, edits, edit, save, remove } = useAgents();
  const servers = useMcp((s) => s.servers);
  const key = agent?.id ?? "new";
  const initial = agent ? specOf(agent) : EMPTY;
  const form = edits[key] ?? initial;
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const dirty = JSON.stringify(form) !== JSON.stringify(initial);
  const change = (c: Partial<AgentSpec>) => edit(key, { ...form, ...c });
  const external = form.tools.filter(isExternal);
  // An agent it asks may change files, within its level.
  const changes =
    external.length > 0 ||
    tools.some((tool) => (tool.risk !== "read" || tool.name === ASK_AGENT) && form.tools.includes(tool.name));
  // Same order as saved: those of Kryn, then those of the servers by name.
  const setExternal = (names: string[]) =>
    change({ tools: [...form.tools.filter((n) => !isExternal(n)), ...[...new Set(names)].sort()] });

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      onSaved(await save(agent?.id ?? null, form));
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const original = async () => {
    try {
      const preset = (await ipc.agentsPresets()).find((p) => p.role === agent?.preset);
      if (preset) edit(key, preset);
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  return (
    <SectionCard
      icon={agent ? UsersRound : Plus}
      title={agent ? agent.name : t("agents.new")}
      actions={
        agent && (
          <>
            {agent.preset && (
              <Button size="sm" variant="ghost" onClick={() => void original()} title={t("agents.originalHint")}>
                <RotateCcw /> {t("agents.original")}
              </Button>
            )}
            <Button
              size="sm"
              variant="outline"
              disabled={edits.new !== undefined}
              title={edits.new && t("agents.duplicateBlocked")}
              onClick={() => onDuplicate(form)}
            >
              <Copy /> {t("agents.duplicate")}
            </Button>
            {!agent.preset && (
              <Button size="sm" variant="destructive" onClick={() => setConfirm(true)}>
                <Trash2 /> {t("common.delete")}
              </Button>
            )}
          </>
        )
      }
    >
      <form onSubmit={submit} className="grid grid-cols-[7.5rem_minmax(0,1fr)] items-start gap-x-4 gap-y-3 px-3 py-3">
        <label htmlFor="ag-name" className={cn(label, "pt-1.5")}>{t("agents.name")}</label>
        <Input
          id="ag-name"
          autoFocus={!agent}
          value={form.name}
          maxLength={60}
          onChange={(e) => change({ name: e.target.value })}
          className="max-w-[26.25rem] select-text"
        />

        <span className={cn(label, "pt-1.5")}>{t("agents.role")}</span>
        <div className="flex flex-wrap gap-1">
          {ROLES.map((r) => (
            <Button
              key={r}
              type="button"
              size="sm"
              variant="ghost"
              aria-pressed={form.role === r}
              className={cn(form.role === r && chosen)}
              onClick={() => change({ role: r })}
            >
              <span className="size-2.5 rounded-[3px]" style={{ backgroundColor: roleColor(r) }} />
              {t(`agents.roleName.${r}`)}
            </Button>
          ))}
        </div>

        <span className={cn(label, "pt-1.5")}>{t("agents.look.title")}</span>
        <LookPicker role={form.role} look={form} onChange={change} />

        <label htmlFor="ag-description" className={cn(label, "pt-1.5")}>{t("agents.description")}</label>
        <Input
          id="ag-description"
          value={form.description}
          maxLength={300}
          placeholder={t(`agents.roleDescription.${form.role}`)}
          onChange={(e) => change({ description: e.target.value })}
          className="select-text"
        />

        <label htmlFor="ag-prompt" className={cn(label, "pt-1.5")}>{t("agents.instructions")}</label>
        <div className="flex flex-col gap-1">
          <textarea
            id="ag-prompt"
            value={form.systemPrompt}
            rows={8}
            maxLength={20_000}
            onChange={(e) => change({ systemPrompt: e.target.value })}
            className="w-full resize-y rounded-md border border-input bg-input/30 px-2.5 py-2 leading-relaxed outline-none select-text focus-visible:border-ring"
          />
          <span className="text-xs text-muted-foreground">{t("agents.instructionsHint")}</span>
        </div>

        <span className={cn(label, "pt-1.5")}>{t("agents.model")}</span>
        <div className="flex flex-col gap-1">
          <div className="flex items-center gap-2">
            <ModelPicker
              value={form.providerId !== null && form.model !== null ? { providerId: form.providerId, model: form.model } : null}
              onChange={(v) => change(v)}
            />
            {form.model !== null && (
              <Button type="button" size="sm" variant="ghost" onClick={() => change({ providerId: null, model: null })}>
                <X /> {t("agents.noModel")}
              </Button>
            )}
          </div>
          <span className="text-xs text-muted-foreground">{t("agents.modelHint")}</span>
        </div>

        <span className={label}>{t("agents.tools")}</span>
        <div className="flex flex-col gap-1.5">
          {tools.map((tool) => (
            <label key={tool.name} className="flex items-baseline gap-2">
              <input
                type="checkbox"
                checked={form.tools.includes(tool.name)}
                onChange={(e) =>
                  change({
                    // Order of the catalogue, as saved.
                    tools: [
                      ...tools
                        .map((x) => x.name)
                        .filter((n) => (n === tool.name ? e.target.checked : form.tools.includes(n))),
                      ...external,
                    ],
                  })
                }
                className="translate-y-0.5 accent-primary"
              />
              <span className="w-32 shrink-0 font-mono text-xs">{tool.name}</span>
              <span className="text-xs text-muted-foreground">{t(`inspector.toolInfo.${tool.name}`)}</span>
            </label>
          ))}
          <p className="text-xs text-muted-foreground">{t("agents.planTool")}</p>
        </div>

        {servers.length > 0 && (
          <>
            <span className={label}>{t("agents.external")}</span>
            <ExternalTools external={external} onChange={setExternal} />
          </>
        )}

        {changes && (
          <>
            <span className={cn(label, "pt-1.5")}>{t("agents.level")}</span>
            <div className="flex flex-col gap-1">
              <div className="flex gap-1">
                {(["readonly", "confirm"] as const).map((l) => (
                  <Button
                    key={l}
                    type="button"
                    size="sm"
                    variant="ghost"
                    aria-pressed={form.permissionLevel === l}
                    className={cn(form.permissionLevel === l && chosen)}
                    onClick={() => change({ permissionLevel: l })}
                  >
                    {t(`chat.${l}`)}
                  </Button>
                ))}
              </div>
              <span className="text-xs text-muted-foreground">{t("agents.levelHint")}</span>
              {external.length > 0 && form.permissionLevel === "readonly" && (
                <span className="text-xs text-warn">{t("agents.externalReadonly")}</span>
              )}
            </div>
          </>
        )}

        {error && <p className="col-span-2 text-destructive select-text">{error}</p>}
        <div className="col-span-2 flex items-center gap-3">
          <Button type="submit" size="sm" disabled={busy || !form.name.trim() || (agent !== null && !dirty)}>
            {agent ? t("common.save") : t("common.create")}
          </Button>
          {(!agent || dirty) && (
            <Button
              type="button"
              size="sm"
              variant="ghost"
              onClick={() => {
                edit(key, null);
                setError(null);
                if (!agent) onClosed();
              }}
            >
              {agent ? t("agents.discard") : t("common.cancel")}
            </Button>
          )}
          {agent && <span className="text-xs text-muted-foreground">{t("agents.savedHint")}</span>}
        </div>
      </form>

      <AlertDialog open={confirm} onOpenChange={setConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("agents.deleteTitle", { name: agent?.name ?? "" })}</AlertDialogTitle>
            <AlertDialogDescription>{t("agents.deleteText")}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => {
                if (agent) remove(agent.id).then(onClosed, (e) => setError(errorMessage(e)));
              }}
            >
              {t("common.delete")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </SectionCard>
  );
}

/** Sessions without agent: the tools of Kryn, and the search of the web and the MCP tools if chosen here. */
function AssistantCard() {
  const servers = useMcp((s) => s.servers);
  const [saved, setSaved] = useState<string[] | null>(null);
  const [tools, setTools] = useState<string[]>([]);
  const [asks, setAsks] = useState(() => settings.get(KEYS.assistantAsks, true));
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    ipc.agentsAssistantTools().then(
      (t) => {
        setSaved(t);
        setTools(t);
      },
      (e) => setError(errorMessage(e)),
    );
  }, []);
  const dirty = saved !== null && JSON.stringify([...tools].sort()) !== JSON.stringify(saved);
  // Saved at once, unlike the tools of the servers being ticked.
  const search = saved?.includes(SEARCH_WEB) ?? false;
  const save = async (next: string[], then: (saved: string[]) => string[]) => {
    setBusy(true);
    try {
      // Those of a server deleted meanwhile are no longer shown, so cannot be unticked.
      const t = await ipc.agentsSetAssistantTools(next.filter((n) => n === SEARCH_WEB || servers.some((s) => n.startsWith(`${s.name}__`))));
      setSaved(t);
      useAgents.setState({ assistantTools: t });
      setTools(then(t));
      setError(null);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <SectionCard icon={Bot} title={t("agents.assistant")}>
      <div className="flex flex-col gap-3 px-3 py-3 text-sm">
        <label className="flex items-baseline gap-2">
          <input
            type="checkbox"
            checked={asks}
            onChange={(e) => {
              setAsks(e.target.checked);
              if (e.target.checked) void settings.remove(KEYS.assistantAsks);
              else settings.set(KEYS.assistantAsks, false);
            }}
            className="translate-y-0.5 accent-primary"
          />
          <span className="flex flex-col">
            {t("agents.assistantAsks")}
            <span className="text-xs text-muted-foreground">{t("agents.assistantAsksHint")}</span>
          </span>
        </label>
        <label className="flex items-baseline gap-2">
          <input
            type="checkbox"
            checked={search}
            disabled={saved === null || busy}
            onChange={(e) => {
              const change = (l: string[]) => (e.target.checked ? [...l, SEARCH_WEB].sort() : l.filter((n) => n !== SEARCH_WEB));
              void save(change(saved ?? []), () => change(tools));
            }}
            className="translate-y-0.5 accent-primary"
          />
          <span className="flex flex-col">
            {t("agents.assistantSearch")}
            <span className="text-xs text-muted-foreground">
              {t("inspector.toolInfo.search_web")} {t("agents.assistantSavedHint")}
            </span>
          </span>
        </label>
        <p className="text-muted-foreground">{t("agents.assistantText")}</p>
        {servers.length === 0 ? (
          <p className="text-xs text-muted-foreground">{t("agents.assistantNoServer")}</p>
        ) : (
          <>
            <span className={label}>{t("agents.external")}</span>
            <ExternalTools external={tools} onChange={(n) => setTools([...new Set(n)].sort())} />
            <span className="text-xs text-muted-foreground">{t("agents.externalReadonly")}</span>
          </>
        )}
        {error && <p className="text-xs whitespace-pre-wrap text-destructive select-text">{translateMessage(error)}</p>}
        {servers.length > 0 && (
          <div className="flex items-center gap-2">
            <Button type="button" size="sm" onClick={() => void save(tools, (t) => t)} disabled={busy || !dirty}>
              {t("common.save")}
            </Button>
            {dirty && (
              <Button type="button" size="sm" variant="ghost" onClick={() => setTools(saved ?? [])}>
                {t("agents.discard")}
              </Button>
            )}
            <span className="text-xs text-muted-foreground">{t("agents.assistantSavedHint")}</span>
          </div>
        )}
      </div>
    </SectionCard>
  );
}

export function AgentsPage() {
  const { agents, edits, edit } = useAgents();
  const [selected, setSelected] = useState<number | "new" | "models" | "assistant" | null>(edits.new ? "new" : (agents[0]?.id ?? null));
  const agent = agents.find((a) => a.id === selected) ?? null;

  return (
    <div className="grid grid-cols-[17.5rem_minmax(0,1fr)] items-start gap-4 p-4">
      <div className="flex flex-col gap-2">
        <div className="flex h-8 items-center">
          <h2 className="text-[0.9375rem] font-semibold">{t("nav.agents")}</h2>
          <Button size="sm" variant="ghost" className="ml-auto" onClick={() => setSelected("new")}>
            <Plus /> {t("agents.new")}
          </Button>
        </div>
        <Button
          variant="ghost"
          aria-pressed={selected === "models"}
          className={cn("justify-start", selected === "models" && chosen)}
          onClick={() => setSelected("models")}
        >
          <Waypoints /> {t("routing.title")}
        </Button>
        <Button
          variant="ghost"
          aria-pressed={selected === "assistant"}
          className={cn("justify-start", selected === "assistant" && chosen)}
          onClick={() => setSelected("assistant")}
        >
          <Bot /> {t("agents.assistant")}
        </Button>
        {agents.map((a) => (
          <AgentCard key={a.id} agent={a} selected={agent?.id === a.id} unsaved={edits[a.id] !== undefined} onSelect={() => setSelected(a.id)} />
        ))}
      </div>
      {selected === "models" && <RoutingCard />}
      {selected === "assistant" && <AssistantCard />}
      {(agent || selected === "new") && (
        <AgentForm
          key={agent?.id ?? "new"}
          agent={agent}
          onSaved={(a) => setSelected(a.id)}
          onDuplicate={(s) => {
            edit("new", { ...s, name: t("agents.copyName", { name: s.name }).slice(0, 60) });
            setSelected("new");
          }}
          onClosed={() => setSelected(agents[0]?.id ?? null)}
        />
      )}
    </div>
  );
}
