import {
  AlertTriangle,
  Boxes,
  Check,
  KeyRound,
  Plug,
  Plus,
  RefreshCw,
  Server,
  Star,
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
import { Input } from "@/components/ui/input";
import { StatusPill } from "@/components/ui/status-pill";
import { Switch } from "@/components/ui/switch";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { formatBytes, formatContext } from "@/lib/format";
import { errorMessage, type ModelInfo, type ProviderConfig, type ProviderInput, type ProviderKind } from "@/lib/ipc";
import { KEYS, settings } from "@/lib/settings";
import { cn } from "@/lib/utils";
import { useProviders } from "@/stores/providers";
import type { LastModel } from "@/stores/sessions";
import { AgyQuota } from "@/features/sessions/AgyQuota";
import { ChatgptSection } from "./ChatgptSection";
import { ModelParamsPanel } from "./ModelParamsPanel";
import { PRESETS } from "./presets";

const KIND_LABEL: Record<ProviderKind, string> = {
  ollama: "Ollama",
  openai: "OpenAI-compatible",
  responses: "OpenAI",
  anthropic: "Anthropic",
  google: "Google",
  antigravity: "Antigravity",
  chatgpt: "ChatGPT",
};

/** An account and not a server: no address, and it does not take the place of another provider. */
const isAccount = (kind: ProviderKind) => kind === "antigravity" || kind === "chatgpt";

/** The address of the preset is the only one that the company documents. */
const official = (kind: ProviderKind) => kind !== "ollama" && kind !== "openai" && !isAccount(kind);
const addressOf = (kind: ProviderKind) =>
  PRESETS.find((p) => p.input.kind === kind)?.input.baseUrl ?? "";

const label = "text-muted-foreground";

function RuntimeDot({ provider }: { provider: ProviderConfig }) {
  const rt = useProviders((s) => (provider.enabled ? s.runtime?.find((r) => r.id === provider.id) : undefined));
  const tone = rt === undefined ? "bg-muted-foreground/40" : rt.reachable ? "bg-ok" : "bg-destructive";
  const title = !provider.enabled ? t("providers.disabled") : rt === undefined ? t("providers.stateUnknown") : rt.reachable ? t("providers.reachable") : rt.error ? translateMessage(rt.error) : t("providers.unreachable");
  return <span className={cn("inline-block size-2 shrink-0 rounded-full", tone)} title={title} />;
}

const origin = (url: string) => (URL.canParse(url.trim()) ? new URL(url.trim()).origin : null);

function ProviderForm({
  initial,
  hasSecret = false,
  onSaved,
  onCancel,
}: {
  initial: ProviderInput;
  hasSecret?: boolean;
  onSaved(p: ProviderConfig): void;
  onCancel?: () => void;
}) {
  const save = useProviders((s) => s.save);
  const [form, setForm] = useState(initial);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const isNew = initial.id === null;
  const agy = form.kind === "antigravity";
  // Turned on and off in the list, not here.
  const dirty = JSON.stringify({ ...form, enabled: initial.enabled }) !== JSON.stringify(initial);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      const saved = await save({ ...form, enabled: initial.enabled });
      setError(null);
      onSaved(saved);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form onSubmit={submit} className="grid grid-cols-[8.75rem_1fr] items-center gap-x-4 gap-y-2.5 px-3 py-3">
      {isNew && (
        <>
          <span className={label}>{t("providers.preset")}</span>
          <div className="flex flex-wrap gap-1.5">
            {PRESETS.map((p) => (
              <Button
                key={p.label ?? ""}
                type="button"
                size="sm"
                variant="outline"
                onClick={() => setForm({ ...form, ...p.input })}
              >
                {p.label ?? t("providers.presetOther")}
              </Button>
            ))}
          </div>
        </>
      )}
      <span className={label}>{t("providers.type")}</span>
      <div className="flex gap-1">
        {(Object.keys(KIND_LABEL) as ProviderKind[]).filter((k) => isNew || k === form.kind || !(isAccount(k) || isAccount(form.kind))).map((k) => (
          <Button
            key={k}
            type="button"
            size="sm"
            variant="ghost"
            aria-pressed={form.kind === k}
            className={cn(form.kind === k && "bg-primary/12 text-primary hover:bg-primary/18 hover:text-primary")}
            onClick={() => setForm({ ...form, kind: k })}
          >
            {KIND_LABEL[k]}
          </Button>
        ))}
      </div>
      <label htmlFor="pv-name" className={label}>{t("providers.name")}</label>
      <Input id="pv-name" value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} className="max-w-[26.25rem] select-text" />
      {agy ? (
        <div className="col-span-2 flex flex-col gap-1.5 rounded-md border border-border bg-accent/30 px-3 py-2 text-xs">
          <p>{t("antigravity.about")}</p>
          <p className="text-warn">{t("antigravity.rules")}</p>
          <p>{t("antigravity.limits")}</p>
          <p>{t("antigravity.privacy")}</p>
          {isNew && <p className="text-muted-foreground">{t("antigravity.addedOff")}</p>}
        </div>
      ) : (<>
      {form.kind === "chatgpt" ? (
        <div className="col-span-2 flex flex-col gap-1.5 rounded-md border border-border bg-accent/30 px-3 py-2 text-xs">
          <p>{t("chatgpt.about")}</p>
          <p>{t("chatgpt.rules")}</p>
          <p>{t("chatgpt.privacy")}</p>
          {isNew && <p className="text-muted-foreground">{t("chatgpt.addedOff")}</p>}
        </div>
      ) : (<>
      <label htmlFor="pv-url" className={label}>{t("providers.address")}</label>
      <div className="flex flex-col gap-1">
        <Input
          id="pv-url"
          value={form.baseUrl}
          placeholder={addressOf(form.kind)}
          onChange={(e) => setForm({ ...form, baseUrl: e.target.value })}
          className="max-w-[26.25rem] font-mono text-xs select-text"
        />
        <span className="text-xs text-muted-foreground">
          {form.kind === "ollama"
            ? t("providers.ollamaAddressHint")
            : official(form.kind)
              ? t("providers.officialAddressHint", { address: addressOf(form.kind) })
              : t("providers.openaiAddressHint")}
        </span>
        {hasSecret && origin(form.baseUrl) !== null && origin(form.baseUrl) !== origin(initial.baseUrl) && (
          <span className="text-xs text-warn">{t("providers.keyWillBeDeleted")}</span>
        )}
      </div>
      </>)}
      <label htmlFor="pv-parallel" className={label}>{t("providers.parallel")}</label>
      <div className="flex flex-col gap-1">
        <Input
          id="pv-parallel"
          type="number"
          min={1}
          max={32}
          value={form.maxParallel ?? ""}
          placeholder={t("providers.parallelDefault")}
          onChange={(e) => setForm({ ...form, maxParallel: e.target.value === "" ? null : Number(e.target.value) })}
          className="max-w-[8.75rem]"
        />
        <span className="text-xs text-muted-foreground">{t("providers.parallelHint")}</span>
      </div>
      </>)}
      {error && <p className="col-span-2 text-destructive select-text">{error}</p>}
      <div className="col-span-2 flex gap-2">
        <Button type="submit" size="sm" disabled={busy || (!isNew && !dirty)}>
          {isNew ? t("common.add") : t("common.save")}
        </Button>
        {onCancel && (
          <Button type="button" size="sm" variant="ghost" onClick={onCancel}>
            {t("common.cancel")}
          </Button>
        )}
      </div>
    </form>
  );
}

function SecretSection({ provider }: { provider: ProviderConfig }) {
  const setSecret = useProviders((s) => s.setSecret);
  const [value, setValue] = useState("");
  const [error, setError] = useState<string | null>(null);

  const run = async (v: string | null) => {
    try {
      await setSecret(provider.id, v);
      setValue("");
      setError(null);
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  return (
    <div className="grid grid-cols-[8.75rem_1fr] items-center gap-x-4 gap-y-2 border-t border-border px-3 py-3">
      <span className={label}>{t("providers.apiKey")}</span>
      <span>
        {provider.hasSecret
          ? t("providers.keyStored")
          : provider.kind === "ollama"
            ? t("providers.keyNoneOllama")
            : official(provider.kind)
              ? t("providers.keyNeeded")
              : t("providers.keyNone")}
      </span>
      <span />
      <form
        className="flex max-w-[32.5rem] gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void run(value);
        }}
      >
        <Input
          type="password"
          autoComplete="off"
          placeholder={provider.hasSecret ? t("providers.replaceKey") : t("providers.enterKey")}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          className="select-text"
        />
        <Button type="submit" size="sm" variant="outline" disabled={!value.trim()}>
          <KeyRound /> {t("common.save")}
        </Button>
        {provider.hasSecret && (
          <Button type="button" size="sm" variant="ghost" onClick={() => void run(null)}>
            {t("common.delete")}
          </Button>
        )}
      </form>
      {official(provider.kind) && (
        <>
          <span />
          <span className="text-xs text-muted-foreground">{t("providers.keyOfficial")}</span>
        </>
      )}
      {error && <p className="col-span-2 text-destructive select-text">{error}</p>}
    </div>
  );
}

function HealthLine({ id }: { id: number }) {
  const h = useProviders((s) => s.health[id]);
  if (!h) return <span className="text-muted-foreground">{t("providers.notTested")}</span>;
  if (h.loading) return <span className="text-muted-foreground">{t("providers.testing")}</span>;
  if ("error" in h) return <span className="text-destructive select-text">{h.error}</span>;
  const d = h.data;
  if (!d.ok) return <span className="text-destructive select-text">{translateMessage(d.error ?? "")}</span>;
  return (
    <span className="flex items-center gap-1.5 text-ok">
      <Check className="size-4" />
      {t("providers.connected")}
      <span className="text-muted-foreground">
        {[d.version && `v${d.version}`, d.modelCount !== null && t("providers.modelCount", { count: d.modelCount }), `${d.latencyMs} ms`]
          .filter(Boolean)
          .join(" · ")}
      </span>
    </span>
  );
}

function Flag({ v }: { v: boolean | null }) {
  if (v === null) return <span className="text-muted-foreground" title={t("models.notReported")}>—</span>;
  return v ? <Check className="size-4 text-ok" /> : <X className="size-4 text-muted-foreground/60" />;
}

function ModelsSection({ provider }: { provider: ProviderConfig }) {
  const entry = useProviders((s) => s.models[provider.id]);
  const loadModels = useProviders((s) => s.loadModels);
  const [showAll, setShowAll] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const [defaultModel, setDefaultModel] = useState(() => settings.get<LastModel | null>(KEYS.defaultModel, null));
  const isDefault = (m: ModelInfo) => defaultModel?.providerId === provider.id && defaultModel.model === m.id;
  const toggleDefault = (m: ModelInfo) => {
    const next = isDefault(m) ? null : { providerId: provider.id, model: m.id };
    if (next) settings.set(KEYS.defaultModel, next);
    else void settings.remove(KEYS.defaultModel);
    setDefaultModel(next);
  };
  const selectedModel =
    entry && !entry.loading && "data" in entry ? entry.data.find((m) => m.id === selected) : undefined;

  let body: React.ReactNode;
  if (!entry && !provider.enabled) {
    body = <p className="px-3 py-3 text-muted-foreground">{t("models.providerDisabled")}</p>;
  } else if (!entry || entry.loading) {
    body = <p className="px-3 py-3 text-muted-foreground">{t("models.loading")}</p>;
  } else if ("error" in entry) {
    body = <p className="px-3 py-3 text-destructive select-text">{entry.error}</p>;
  } else {
    // Embeddings and non-text models cannot be used in a chat session: hidden by default.
    const usable = (m: ModelInfo) => m.kind === "chat" || m.kind === "unknown";
    const hidden = entry.data.filter((m) => !usable(m));
    const rows = showAll ? entry.data : entry.data.filter(usable);
    body = (
      <>
        {entry.data.length === 0 ? (
          <p className="px-3 py-3 text-muted-foreground">{t("models.none")}</p>
        ) : (
          <table className="w-full table-fixed text-left text-xs">
            <thead className="text-muted-foreground">
              <tr className="border-b border-border">
                <th className="w-[1.875rem] px-1 py-1.5" aria-label={t("models.isDefault")} />
                <th className="w-[34%] px-3 py-1.5 font-medium">{t("models.model")}</th>
                <th className="w-[16%] px-3 py-1.5 font-medium">{t("models.details")}</th>
                <th className="w-[9%] px-3 py-1.5 font-medium">{t("models.context")}</th>
                <th className="w-[8%] px-3 py-1.5 font-medium">{t("models.tools")}</th>
                <th className="w-[8%] px-3 py-1.5 font-medium">{t("models.vision")}</th>
                <th className="w-[10%] px-3 py-1.5 font-medium">{t("models.size")}</th>
                <th className="w-[15%] px-3 py-1.5 font-medium">{t("models.state")}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((m) => (
                <tr
                  key={m.id}
                  onClick={() => usable(m) && setSelected(m.id === selected ? null : m.id)}
                  className={cn(
                    "border-b border-border last:border-0",
                    usable(m) ? "cursor-default hover:bg-accent/40" : "text-muted-foreground",
                    m.id === selected && "bg-primary/10 hover:bg-primary/10",
                  )}
                >
                  <td className="px-1 py-1.5 text-center">
                    {usable(m) && provider.kind !== "antigravity" && (
                      <button
                        type="button"
                        title={isDefault(m) ? t("models.unsetDefault") : t("models.setDefault")}
                        onClick={(e) => {
                          e.stopPropagation();
                          toggleDefault(m);
                        }}
                        className={cn("align-middle", isDefault(m) ? "text-warn" : "text-muted-foreground/40 hover:text-muted-foreground")}
                      >
                        <Star className={cn("size-3.5", isDefault(m) && "fill-current")} />
                      </button>
                    )}
                  </td>
                  <td className="truncate px-3 py-1.5" title={m.id}>
                    <span className="font-mono text-foreground select-text">{m.id}</span>
                    {m.kind === "embedding" && <span className="ml-2">{t("models.embedding")}</span>}
                    {m.kind === "other" && <span className="ml-2">{t("models.otherUse")}</span>}
                    {m.note && (
                      <AlertTriangle className="ml-1.5 inline size-3.5 align-[-2px] text-warn" aria-label={translateMessage(m.note)}>
                        <title>{translateMessage(m.note)}</title>
                      </AlertTriangle>
                    )}
                  </td>
                  <td className="truncate px-3 py-1.5">{m.details ?? "—"}</td>
                  <td className="px-3 py-1.5">{formatContext(m.contextLength)}</td>
                  <td className="px-3 py-1.5" title={m.toolsSetting === null ? undefined : t("models.yourSetting")}>
                    <Flag v={m.toolsSetting ?? m.supportsTools} />
                  </td>
                  <td className="px-3 py-1.5"><Flag v={m.supportsVision} /></td>
                  <td className="px-3 py-1.5">{formatBytes(m.sizeBytes)}</td>
                  <td className="px-3 py-1.5">
                    {m.loaded === null ? "—" : m.loaded ? <StatusPill tone="ok" label={t("models.loaded")} /> : t("models.available")}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        {entry.data.some(usable) && (
          <p className="border-t border-border px-3 py-2 text-xs text-muted-foreground">
            {t(provider.kind === "antigravity" ? "antigravity.modelsHint" : "models.hint")}
          </p>
        )}
        {entry.data.length > 0 && entry.data.every((m) => m.kind === "unknown") && (
          <p className="border-t border-border px-3 py-2 text-xs text-muted-foreground">
            {t("models.onlyIds")}
          </p>
        )}
        {hidden.length > 0 && (
          <p className="border-t border-border px-3 py-2 text-xs text-muted-foreground">
            {showAll ? t("models.shown", { count: hidden.length }) : t("models.hidden", { count: hidden.length })}{" "}
            <button type="button" className="text-primary hover:underline" onClick={() => setShowAll(!showAll)}>
              {showAll ? t("models.hide") : t("models.show")}
            </button>
          </p>
        )}
      </>
    );
  }

  return (
    <>
    <SectionCard
      icon={Boxes}
      title={t("models.title")}
      actions={
        <Button size="sm" variant="ghost" onClick={() => loadModels(provider.id)} title={t("models.refreshHint")}>
          <RefreshCw /> {t("common.refresh")}
        </Button>
      }
    >
      {body}
    </SectionCard>
    {selectedModel && <ModelParamsPanel key={selectedModel.id} provider={provider} model={selectedModel} />}
    </>
  );
}

function ProviderDetail({ provider, onDeleted }: { provider: ProviderConfig; onDeleted(): void }) {
  const { test, loadModels, remove } = useProviders();
  const health = useProviders((s) => s.health[provider.id]);
  const models = useProviders((s) => s.models[provider.id]);
  const [confirm, setConfirm] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // First display: test and list models once. Nothing is asked to a disabled provider
  // unless the user clicks "Test".
  useEffect(() => {
    if (!provider.enabled) return;
    if (!health) void test(provider.id);
    if (!models) void loadModels(provider.id);
  }, [provider.id, provider.enabled, health, models, test, loadModels]);

  const initial: ProviderInput = {
    id: provider.id,
    kind: provider.kind,
    name: provider.name,
    baseUrl: provider.baseUrl,
    enabled: provider.enabled,
    maxParallel: provider.maxParallel,
  };

  return (
    <div className="flex min-w-0 flex-col gap-4">
      <SectionCard
        icon={Server}
        title={provider.name}
        actions={
          <>
            {!provider.enabled && <StatusPill tone="idle" label={t("providers.disabled")} />}
            <Button size="sm" variant="outline" onClick={() => { void test(provider.id); void loadModels(provider.id); }}>
              <Plug /> {t("providers.test")}
            </Button>
            <Button size="sm" variant="destructive" onClick={() => setConfirm(true)}>
              <Trash2 /> {t("providers.deleteEllipsis")}
            </Button>
          </>
        }
      >
        <div className="flex items-center gap-3 border-b border-border px-3 py-2">
          <span className={cn(label, "w-[8.75rem] shrink-0")}>{t("providers.connection")}</span>
          <HealthLine id={provider.id} />
        </div>
        <ProviderForm key={JSON.stringify({ ...initial, enabled: null })} initial={initial} hasSecret={provider.hasSecret} onSaved={() => undefined} />
        {provider.kind === "chatgpt" ? (
          <ChatgptSection provider={provider} />
        ) : provider.kind !== "antigravity" ? (
          <SecretSection provider={provider} />
        ) : (
          provider.enabled && (
            <div className="flex items-center gap-3 border-t border-border px-3 py-2">
              <span className={cn(label, "w-[8.75rem] shrink-0")}>{t("antigravity.quota")}</span>
              <AgyQuota />
            </div>
          )
        )}
        {error && <p className="px-3 pb-3 text-destructive select-text">{error}</p>}
      </SectionCard>

      <ModelsSection provider={provider} />

      <AlertDialog open={confirm} onOpenChange={setConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("providers.deleteTitle", { name: provider.name })}</AlertDialogTitle>
            <AlertDialogDescription>
              {provider.kind === "chatgpt" ? t("chatgpt.deleteText") : provider.hasSecret ? t("providers.deleteTextWithKey") : t("providers.deleteText")}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => {
                remove(provider.id).then(onDeleted, (e) => setError(errorMessage(e)));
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

export function ProvidersPage() {
  const providers = useProviders((s) => s.providers);
  const save = useProviders((s) => s.save);
  const [selected, setSelected] = useState<number | "new" | null>(providers[0]?.id ?? null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const toggle = async (p: ProviderConfig, enabled: boolean) => {
    setBusy(true);
    try {
      await save({ id: p.id, kind: p.kind, name: p.name, baseUrl: p.baseUrl, enabled, maxParallel: p.maxParallel });
      setError(null);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const current = typeof selected === "number" ? providers.find((p) => p.id === selected) : undefined;

  return (
    <div className="grid grid-cols-[16.25rem_1fr] items-start gap-4 p-4">
      <SectionCard
        icon={Server}
        title={t("providers.title")}
        actions={
          <Button size="sm" variant="ghost" onClick={() => setSelected("new")}>
            <Plus /> {t("common.add")}
          </Button>
        }
      >
        {providers.length === 0 ? (
          <p className="px-3 py-3 text-muted-foreground">{t("providers.none")}</p>
        ) : (
          <ul className="py-1">
            {providers.map((p) => (
              <li key={p.id} className={cn("flex items-center pr-3 hover:bg-accent/60", selected === p.id && "bg-primary/10")}>
                <button
                  type="button"
                  onClick={() => setSelected(p.id)}
                  className={cn(
                    "flex min-w-0 flex-1 items-center gap-2 px-3 py-1.5 text-left",
                    !p.enabled && "text-muted-foreground",
                  )}
                >
                  <RuntimeDot provider={p} />
                  <span className="min-w-0 flex-1 truncate font-medium">{p.name}</span>
                  <span className="shrink-0 text-xs text-muted-foreground">{KIND_LABEL[p.kind]}</span>
                </button>
                <Switch
                  checked={p.enabled}
                  disabled={busy}
                  label={t(p.enabled ? "providers.turnOff" : "providers.turnOn", { name: p.name })}
                  onChange={(v) => void toggle(p, v)}
                />
              </li>
            ))}
          </ul>
        )}
        {error && <p className="px-3 pb-3 text-destructive select-text">{error}</p>}
        {providers.length > 0 && (
          <p className="border-t border-border px-3 py-2 text-xs text-muted-foreground">{t("providers.enabledHint")}</p>
        )}
      </SectionCard>

      {selected === "new" && (
        <SectionCard icon={Plus} title={t("providers.new")}>
          <ProviderForm
            initial={{ id: null, kind: "ollama", name: "", baseUrl: "", enabled: true, maxParallel: null }}
            onSaved={(p) => setSelected(p.id)}
            onCancel={() => setSelected(providers[0]?.id ?? null)}
          />
        </SectionCard>
      )}
      {current && <ProviderDetail key={current.id} provider={current} onDeleted={() => setSelected(null)} />}
      {selected === null && providers.length === 0 && (
        <p className="pt-2 text-muted-foreground">
          {t("providers.noneHint")}
        </p>
      )}
    </div>
  );
}
