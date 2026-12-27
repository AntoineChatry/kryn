import { Blocks, LogIn, LogOut, Plus, RotateCcw, ScrollText, ShieldAlert, Trash2, Wrench, X } from "lucide-react";
import { useState } from "react";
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
import { StatusPill, type StatusTone } from "@/components/ui/status-pill";
import { Switch } from "@/components/ui/switch";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { errorMessage, type McpInput, type McpServer } from "@/lib/ipc";
import { visibleLines, visibleText } from "@/lib/tool-calls";
import { cn } from "@/lib/utils";
import { useMcp } from "@/stores/mcp";

const label = "text-muted-foreground";

const TONE: Record<McpServer["state"], StatusTone> = { stopped: "idle", starting: "warn", ready: "ok", failed: "error" };

const inputOf = (s: McpServer): McpInput => ({
  id: s.id,
  name: s.name,
  url: s.url,
  command: s.command,
  args: s.args,
  env: s.env.map((name) => ({ name, value: null })),
  enabled: s.enabled,
});

const EMPTY: McpInput = { id: null, name: "", url: null, command: "", args: [], env: [], enabled: true };

const origin = (url: string | null) => {
  try {
    return url === null ? null : new URL(url).origin;
  } catch {
    return undefined;
  }
};

function ServerForm({ initial, onSaved, onCancel }: { initial: McpInput; onSaved(id: number): void; onCancel?(): void }) {
  const save = useMcp((s) => s.save);
  const [form, setForm] = useState(initial);
  const [args, setArgs] = useState(initial.args.join("\n"));
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const isNew = initial.id === null;
  const remote = form.url !== null;
  const input: McpInput = {
    ...form,
    args: args.split("\n").map((a) => a.trim()).filter(Boolean),
    // Turned on and off in the list, not here.
    enabled: initial.enabled,
  };
  const dirty = JSON.stringify(input) !== JSON.stringify(initial);
  // A value is never sent to another server than the one it was entered for.
  const stored = (name: string) => origin(form.url) === origin(initial.url) && initial.env.some((v) => v.name === name);
  const change = (i: number, c: Partial<McpInput["env"][number]>) =>
    setForm({ ...form, env: form.env.map((v, j) => (j === i ? { ...v, ...c } : v)) });

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      const id = await save(input);
      setError(null);
      onSaved(id);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form onSubmit={submit} className="grid grid-cols-[8.75rem_minmax(0,1fr)] items-start gap-x-4 gap-y-2.5 px-3 py-3">
      <p className="col-span-2 flex items-start gap-2 text-xs text-warn">
        <ShieldAlert className="size-4 shrink-0" />
        {t(remote ? "mcp.warningRemote" : "mcp.warning")}
      </p>
      {isNew && (
        <>
          <span className={cn(label, "pt-1")}>{t("mcp.place")}</span>
          <div className="flex gap-1">
            {[false, true].map((r) => (
              <Button
                key={String(r)}
                type="button"
                size="sm"
                variant="ghost"
                className={cn(r === remote && "bg-primary/10 text-primary hover:bg-primary/15 hover:text-primary")}
                aria-pressed={r === remote}
                onClick={() => setForm({ ...form, url: r ? "" : null, env: [] })}
              >
                {t(r ? "mcp.placeRemote" : "mcp.placeLocal")}
              </Button>
            ))}
          </div>
        </>
      )}
      <label htmlFor="mcp-name" className={cn(label, "pt-1.5")}>{t("mcp.name")}</label>
      <div className="flex flex-col gap-1">
        <Input
          id="mcp-name"
          value={form.name}
          maxLength={24}
          disabled={!isNew}
          onChange={(e) => setForm({ ...form, name: e.target.value })}
          className="max-w-[26.25rem] select-text"
        />
        <span className="text-xs text-muted-foreground">{t("mcp.nameHint")}</span>
      </div>
      {remote ? (
        <>
          <label htmlFor="mcp-url" className={cn(label, "pt-1.5")}>{t("mcp.url")}</label>
          <div className="flex flex-col gap-1">
            <Input
              id="mcp-url"
              value={form.url ?? ""}
              placeholder="https://mcp.example.com/mcp"
              onChange={(e) => setForm({ ...form, url: e.target.value })}
              className="max-w-[35rem] font-mono text-xs select-text"
            />
            <span className="text-xs text-muted-foreground">{t("mcp.urlHint")}</span>
          </div>
        </>
      ) : (
        <>
          <label htmlFor="mcp-command" className={cn(label, "pt-1.5")}>{t("mcp.command")}</label>
          <div className="flex flex-col gap-1">
            <Input
              id="mcp-command"
              value={form.command}
              placeholder="npx"
              onChange={(e) => setForm({ ...form, command: e.target.value })}
              className="max-w-[26.25rem] font-mono text-xs select-text"
            />
            <span className="text-xs text-muted-foreground">{t("mcp.commandHint")}</span>
          </div>
          <label htmlFor="mcp-args" className={cn(label, "pt-1.5")}>{t("mcp.args")}</label>
          <div className="flex flex-col gap-1">
            <textarea
              id="mcp-args"
              value={args}
              rows={4}
              spellCheck={false}
              placeholder={"-y\n@modelcontextprotocol/server-filesystem\nC:\\Docs"}
              onChange={(e) => setArgs(e.target.value)}
              className="w-full resize-y rounded-md border border-input bg-input/30 px-2.5 py-2 font-mono text-xs outline-none select-text focus-visible:border-ring"
            />
            <span className="text-xs text-muted-foreground">{t("mcp.argsHint")}</span>
          </div>
        </>
      )}
      <span className={cn(label, "pt-1.5")}>{t(remote ? "mcp.headers" : "mcp.env")}</span>
      <div className="flex flex-col gap-1.5">
        {form.env.map((v, i) => (
          <div key={i} className="flex max-w-[35rem] gap-2">
            <Input
              value={v.name}
              aria-label={t("mcp.envName")}
              placeholder={t("mcp.envName")}
              onChange={(e) => change(i, { name: e.target.value })}
              className="font-mono text-xs select-text"
            />
            <Input
              type="password"
              autoComplete="off"
              value={v.value ?? ""}
              aria-label={t("mcp.envValue")}
              placeholder={stored(v.name) ? t("mcp.envStored") : t("mcp.envValue")}
              // Emptied: the stored value stays.
              onChange={(e) => change(i, { value: e.target.value || null })}
              className="select-text"
            />
            <Button
              type="button"
              size="sm"
              variant="ghost"
              title={t("common.delete")}
              aria-label={t("common.delete")}
              onClick={() => setForm({ ...form, env: form.env.filter((_, j) => j !== i) })}
            >
              <X />
            </Button>
          </div>
        ))}
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="self-start"
          onClick={() => setForm({ ...form, env: [...form.env, { name: "", value: null }] })}
        >
          <Plus /> {t(remote ? "mcp.addHeader" : "mcp.addVariable")}
        </Button>
        <span className="text-xs text-muted-foreground">{t(remote ? "mcp.headersHint" : "mcp.envHint")}</span>
      </div>
      {error && <p className="col-span-2 text-destructive select-text">{error}</p>}
      <div className="col-span-2 flex gap-2">
        <Button type="submit" size="sm" disabled={busy || (!isNew && !dirty)}>
          {isNew ? t(remote ? "mcp.addAndConnect" : "mcp.addAndStart") : t("common.save")}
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

function ServerDetail({ server, onDeleted }: { server: McpServer; onDeleted(): void }) {
  const { restart, remove, signIn, signOut, load } = useMcp();
  const [signingIn, setSigningIn] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const initial = inputOf(server);
  const run = async (action: Promise<void>) => {
    setBusy(true);
    try {
      await action;
      setError(null);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex min-w-0 flex-col gap-4">
      <SectionCard
        icon={Blocks}
        title={server.name}
        actions={
          <>
            <StatusPill tone={TONE[server.state]} label={t(`mcp.state.${server.state}`)} />
            {server.enabled && server.url !== null && (
              // Not disabled while the user signs in: another click opens the page again.
              <Button
                size="sm"
                variant="outline"
                disabled={busy}
                onClick={async () => {
                  if (server.signedIn) return void run(signOut(server.id));
                  setSigningIn(true);
                  setError(null);
                  try {
                    await signIn(server.id, t("mcp.signInPage"));
                    setSigningIn(false);
                  } catch (e) {
                    // Replaced by another attempt, which goes on.
                    if ((e as { message?: string }).message === "The sign-in was cancelled.") return;
                    setError(errorMessage(e));
                    setSigningIn(false);
                  }
                }}
              >
                {server.signedIn ? <LogOut /> : <LogIn />} {t(server.signedIn ? "mcp.signOut" : "mcp.signIn")}
              </Button>
            )}
            {server.enabled && (
              <Button size="sm" variant="outline" disabled={busy} onClick={() => void run(restart(server.id))}>
                <RotateCcw /> {t("mcp.restart")}
              </Button>
            )}
            <Button size="sm" variant="destructive" disabled={busy} onClick={() => setConfirm(true)}>
              <Trash2 /> {t("common.delete")}
            </Button>
          </>
        }
      >
        {server.error && (
          <p className="border-b border-border px-3 py-2 text-destructive select-text">{visibleLines(translateMessage(server.error))}</p>
        )}
        {error && <p className="border-b border-border px-3 py-2 text-destructive select-text">{error}</p>}
        {signingIn && <p className="border-b border-border px-3 py-2 text-muted-foreground">{t("mcp.signingIn")}</p>}
        <ServerForm
          key={JSON.stringify({ ...initial, enabled: null })}
          initial={initial}
          onSaved={() => undefined}
        />
      </SectionCard>

      <SectionCard icon={Wrench} title={t("mcp.tools", { count: server.tools.length })}>
        <p className="border-b border-border px-3 py-2 text-xs text-muted-foreground">
          {t(server.state === "ready" ? "mcp.toolsHint" : "mcp.toolsOld")}
        </p>
        <ul className="flex flex-col">
          {server.tools.map((tool, i) => (
            <li key={i} className="flex flex-col gap-0.5 border-b border-border px-3 py-2 last:border-0">
              <span className="flex items-center gap-2 font-mono text-xs select-text">
                {visibleText(tool.original)}
                {!tool.usable && <StatusPill tone="warn" label={t("mcp.unusable")} title={t("mcp.unusableHint")} />}
              </span>
              <span className="line-clamp-3 text-xs text-muted-foreground select-text" title={visibleLines(tool.description)}>
                {visibleText(tool.description.replace(/\s+/g, " "))}
              </span>
            </li>
          ))}
        </ul>
      </SectionCard>

      {server.state !== "stopped" && server.url === null && (
        <SectionCard
          icon={ScrollText}
          title={t("mcp.log")}
          actions={
            <Button size="sm" variant="ghost" onClick={() => void load()}>
              {t("common.refresh")}
            </Button>
          }
        >
          <pre className="max-h-72 overflow-auto px-3 py-2 font-mono text-[0.6875rem] whitespace-pre-wrap select-text">
            {visibleLines(server.log) || t("mcp.logEmpty")}
          </pre>
        </SectionCard>
      )}

      <AlertDialog open={confirm} onOpenChange={setConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("mcp.deleteTitle", { name: server.name })}</AlertDialogTitle>
            <AlertDialogDescription>{t(server.url === null ? "mcp.deleteText" : "mcp.deleteTextRemote")}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => void run(remove(server.id).then(onDeleted))}
            >
              {t("common.delete")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

export function McpPage() {
  const { servers, save } = useMcp();
  const [selected, setSelected] = useState<number | "new" | null>(servers[0]?.id ?? null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const current = servers.find((s) => s.id === selected);

  const toggle = async (s: McpServer, enabled: boolean) => {
    setBusy(true);
    try {
      await save({ ...inputOf(s), enabled });
      setError(null);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="grid grid-cols-[16.25rem_minmax(0,1fr)] items-start gap-4 p-4">
      <SectionCard
        icon={Blocks}
        title={t("nav.mcp")}
        actions={
          <Button size="sm" variant="ghost" onClick={() => setSelected("new")}>
            <Plus /> {t("common.add")}
          </Button>
        }
      >
        {servers.length === 0 ? (
          <p className="px-3 py-3 text-muted-foreground">{t("mcp.none")}</p>
        ) : (
          <ul className="py-1">
            {servers.map((s) => (
              <li key={s.id} className={cn("flex items-center pr-3 hover:bg-accent/60", selected === s.id && "bg-primary/10")}>
                <button
                  type="button"
                  onClick={() => setSelected(s.id)}
                  className={cn("flex min-w-0 flex-1 items-center gap-2 px-3 py-1.5 text-left", !s.enabled && "text-muted-foreground")}
                >
                  <span
                    title={t(`mcp.state.${s.state}`)}
                    className={cn(
                      "size-2 shrink-0 rounded-full",
                      { stopped: "bg-muted-foreground/40", starting: "bg-warn", ready: "bg-ok", failed: "bg-destructive" }[s.state],
                    )}
                  />
                  <span className="min-w-0 flex-1 truncate font-medium">{s.name}</span>
                </button>
                <Switch
                  checked={s.enabled}
                  disabled={busy}
                  label={t(s.enabled ? "mcp.turnOff" : "mcp.turnOn", { name: s.name })}
                  onChange={(v) => void toggle(s, v)}
                />
              </li>
            ))}
          </ul>
        )}
        {error && <p className="px-3 pb-3 text-destructive select-text">{error}</p>}
        <p className="border-t border-border px-3 py-2 text-xs text-muted-foreground">
          {t(servers.length === 0 ? "mcp.noneHint" : "mcp.enabledHint")}
        </p>
      </SectionCard>

      {selected === "new" && (
        <SectionCard icon={Plus} title={t("mcp.new")}>
          <ServerForm initial={EMPTY} onSaved={setSelected} onCancel={() => setSelected(servers[0]?.id ?? null)} />
        </SectionCard>
      )}
      {current && <ServerDetail key={current.id} server={current} onDeleted={() => setSelected(null)} />}
    </div>
  );
}
