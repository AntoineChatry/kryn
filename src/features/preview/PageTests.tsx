import { CircleCheck, CircleX, Eraser, LoaderCircle, Play, Square, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { formatNumber, t } from "@/i18n";
import { sessionTitle } from "@/lib/format";
import { errorMessage, ipc, type PageReplay, type PageStep, type PageTest, type PageTestDraft, type Session } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";

const field = "w-full rounded-md border border-input bg-input/20 px-2 outline-none select-text focus:border-ring";

const OPEN_WAIT_MS = 15_000;

/** One line; the element was described by the page. */
const stepText = (s: PageStep) =>
  visibleText([t(`tools.act.${s.action}`), s.element === "page" ? null : s.element, s.value !== null && (s.element?.startsWith("password field ") && (s.action !== "press" || s.value.length === 1) ? "•••" : JSON.stringify(s.value))].filter(Boolean).join(" "));

/** Above the page, which would hide a dialog. `onOpen`: shows this address, `ready` once there is a page. */
export function PageTests({ project, session, ready, onOpen }: { project: number; session: Session | null; ready: boolean; onOpen(address: string): void }) {
  const [tests, setTests] = useState<PageTest[]>([]);
  const [draft, setDraft] = useState<{ session: number; content: PageTestDraft } | null>(null);
  /** Waits for a page to be open. */
  const [next, setNext] = useState<PageTest | null>(null);
  const [playing, setPlaying] = useState<{ id: number; step: number | null } | null>(null);
  const [results, setResults] = useState<Record<number, PageReplay>>({});
  const [removing, setRemoving] = useState<number | null>(null);
  const [note, setNote] = useState<string | null>(null);

  const load = useCallback(() => {
    ipc.pageTestsList(project).then(setTests, (e) => setNote(errorMessage(e)));
  }, [project]);
  useEffect(load, [load]);
  // The page closes with the panel, but not when only the tests are hidden.
  useEffect(() => () => void ipc.pageTestsStop().catch(() => undefined), []);

  const play = useCallback(async (test: PageTest) => {
    setNote(null);
    setResults(({ [test.id]: _, ...rest }) => rest);
    setPlaying({ id: test.id, step: null });
    try {
      const result = await ipc.pageTestsRun(test.id, (step) => setPlaying((p) => (p?.id === test.id ? { ...p, step } : p)));
      setResults((r) => ({ ...r, [test.id]: result }));
    } catch (e) {
      setNote(errorMessage(e));
    } finally {
      setPlaying(null);
    }
  }, []);
  useEffect(() => {
    if (!next) return;
    if (ready) {
      setNext(null);
      return void play(next);
    }
    const timer = window.setTimeout(() => {
      setNext(null);
      setNote(t("preview.tests.why.notLoaded"));
    }, OPEN_WAIT_MS);
    return () => window.clearTimeout(timer);
  }, [next, ready, play]);

  const keep = async () => {
    if (!session) return;
    setNote(null);
    try {
      const content = await ipc.pageTestsDraft(session.id);
      if (content) setDraft({ session: session.id, content });
      else setNote(t("preview.tests.nothing"));
    } catch (e) {
      setNote(errorMessage(e));
    }
  };
  const remove = async (id: number) => {
    if (removing !== id) return setRemoving(id);
    setRemoving(null);
    try {
      await ipc.pageTestsRemove(id);
      load();
    } catch (e) {
      setNote(errorMessage(e));
    }
  };
  const setFresh = async (test: PageTest) => {
    try {
      const changed = await ipc.pageTestsSetFresh(test.id, !test.fresh);
      setTests((all) => all.map((x) => (x.id === test.id ? changed : x)));
    } catch (e) {
      setNote(errorMessage(e));
    }
  };
  const busy = playing !== null || next !== null;

  return (
    <section aria-label={t("preview.tests.title")} className="flex max-h-[45%] shrink-0 flex-col gap-2 overflow-auto border-b border-border px-3 py-2 text-xs">
      {draft ? (
        <Keep
          key={draft.session}
          {...draft}
          onClose={() => setDraft(null)}
          onKept={() => {
            setDraft(null);
            load();
          }}
        />
      ) : (
        <>
          <div className="flex items-center gap-2">
            <h3 className="min-w-0 flex-1 truncate font-medium">{t("preview.tests.title")}</h3>
            <Button type="button" size="xs" variant="secondary" disabled={!session} title={session ? t("preview.tests.keepHint", { title: sessionTitle(session.title) }) : t("preview.noSession")} onClick={() => void keep()}>
              {t("preview.tests.keep")}
            </Button>
          </div>
          {tests.length === 0 && <p className="text-muted-foreground">{t("preview.tests.none")}</p>}
          <ul className="flex flex-col gap-1.5">
            {tests.map((test) => (
              <li key={test.id}>
                <div className="flex items-center gap-1.5">
                  <span className="min-w-0 flex-1 truncate" title={test.steps.map((s, i) => `${i + 1}. ${stepText(s)}`).join("\n")}>
                    {test.name}
                  </span>
                  {playing?.id === test.id ? (
                    <Button type="button" size="xs" variant="destructive" onClick={() => void ipc.pageTestsStop()}>
                      <Square /> {t("chat.stop")}
                    </Button>
                  ) : (
                    <Button
                      type="button"
                      size="xs"
                      variant="ghost"
                      disabled={busy}
                      aria-label={t("preview.tests.playOf", { name: test.name })}
                      onClick={() => {
                        if (ready) return void play(test);
                        setNext(test);
                        onOpen(test.address);
                      }}
                    >
                      <Play /> {t("preview.tests.play")}
                    </Button>
                  )}
                  <Button
                    type="button"
                    size="xs"
                    variant={test.fresh ? "secondary" : "ghost"}
                    disabled={busy}
                    aria-pressed={test.fresh}
                    aria-label={t("preview.tests.freshOf", { name: test.name })}
                    title={t(test.fresh ? "preview.tests.freshOn" : "preview.tests.freshOff")}
                    onClick={() => void setFresh(test)}
                  >
                    <Eraser />
                  </Button>
                  <Button
                    type="button"
                    size="xs"
                    variant={removing === test.id ? "destructive" : "ghost"}
                    disabled={busy}
                    aria-label={t("preview.tests.removeOf", { name: test.name })}
                    onClick={() => void remove(test.id)}
                    onBlur={() => setRemoving(null)}
                  >
                    {removing === test.id ? t("preview.tests.removeSure") : <Trash2 />}
                  </Button>
                </div>
                {(playing?.id === test.id || next?.id === test.id) && (
                  <p className="flex items-center gap-1.5 text-muted-foreground">
                    <LoaderCircle className="size-3.5 shrink-0 animate-spin" />
                    <span className="min-w-0 truncate">{progress(test, playing?.step ?? null)}</span>
                  </p>
                )}
                {results[test.id] && <Result test={test} result={results[test.id]} />}
              </li>
            ))}
          </ul>
        </>
      )}
      {note && <p className="text-muted-foreground select-text">{note}</p>}
    </section>
  );
}

function progress(test: PageTest, step: number | null): string {
  if (step === null) return t("preview.tests.opening");
  if (step >= test.steps.length) return t("preview.tests.checking");
  return `${t("preview.tests.step", { n: step + 1, total: test.steps.length })} · ${stepText(test.steps[step])}`;
}

export function Result({ test, result }: { test: PageTest; result: PageReplay }) {
  const f = result.failure;
  if (!f)
    return (
      <p className="flex items-center gap-1.5 text-ok">
        <CircleCheck className="size-3.5 shrink-0" /> {t("preview.tests.passed", { s: formatNumber(result.durationMs / 1000, 1) })}
      </p>
    );
  const step = f.step === null ? undefined : test.steps[f.step];
  const place =
    f.why === "stopped" ? null : f.step === null ? t("preview.tests.failedStart") : step ? t("preview.tests.failedAt", { n: f.step + 1, total: test.steps.length }) : t("preview.tests.failedEnd");
  return (
    <div className="flex gap-1.5">
      <CircleX className="mt-px size-3.5 shrink-0 text-destructive" />
      <div className="min-w-0 break-words select-text">
        {place && <p className="text-destructive">{place}</p>}
        {step && <p className="font-mono">{stepText(step)}</p>}
        <p>{t(`preview.tests.why.${f.why}`)}</p>
        {f.missing.map((m) => (
          <p key={m} className="font-mono">
            {m}
          </p>
        ))}
        {f.detail && <p className="font-mono text-muted-foreground">{visibleText(f.detail)}</p>}
      </div>
    </div>
  );
}

function Keep({ session, content, onClose, onKept }: { session: number; content: PageTestDraft; onClose(): void; onKept(): void }) {
  const [name, setName] = useState("");
  const [steps, setSteps] = useState(content.steps);
  const [expected, setExpected] = useState("");
  const [fresh, setFresh] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const lines = expected.split("\n").map((l) => l.trim()).filter(Boolean);
  const save = async () => {
    try {
      await ipc.pageTestsSave(session, { name, address: content.address, steps, expected: lines, fresh });
      onKept();
    } catch (e) {
      setError(errorMessage(e));
    }
  };
  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <input value={name} autoFocus maxLength={100} aria-label={t("preview.tests.name")} placeholder={t("preview.tests.name")} onChange={(e) => setName(e.target.value)} className={`h-7 ${field}`} />
      <p className="break-all text-muted-foreground">{t("preview.tests.steps", { address: content.address })}</p>
      <ol className="flex flex-col gap-0.5">
        {steps.map((s, i) => (
          <li key={i} className="flex items-start gap-1.5">
            <span className="w-5 shrink-0 text-right text-muted-foreground tabular-nums">{i + 1}.</span>
            <span className="min-w-0 flex-1 font-mono break-words select-text">{stepText(s)}</span>
            <button type="button" className="shrink-0 rounded p-0.5 text-muted-foreground hover:bg-accent hover:text-foreground" title={t("preview.tests.removeStep")} aria-label={t("preview.tests.removeStep")} onClick={() => setSteps(steps.filter((x) => x !== s))}>
              <X className="size-3.5" />
            </button>
          </li>
        ))}
      </ol>
      {steps.some((s) => s.action === "fill") && <p className="text-muted-foreground">{t("preview.tests.values")}</p>}
      <label className="flex flex-col gap-1">
        {t("preview.tests.expected")}
        <textarea value={expected} rows={2} onChange={(e) => setExpected(e.target.value)} className={`py-1 font-mono ${field}`} />
      </label>
      {content.suggestions.some((s) => !lines.includes(s)) && (
        <div className="flex flex-wrap items-center gap-1">
          <span className="text-muted-foreground">{t("preview.tests.suggestions")}</span>
          {content.suggestions
            .filter((s) => !lines.includes(s))
            .map((s) => (
              <button key={s} type="button" className="max-w-full truncate rounded-md border border-border px-1.5 py-0.5 font-mono hover:bg-accent" onClick={() => setExpected([...lines, s].join("\n"))}>
                {visibleText(s)}
              </button>
            ))}
        </div>
      )}
      <label className="flex items-start gap-1.5">
        <input type="checkbox" checked={fresh} onChange={(e) => setFresh(e.target.checked)} className="mt-0.5 accent-primary" />
        {t("preview.tests.fresh")}
      </label>
      {error && <p className="text-destructive">{error}</p>}
      <div className="flex gap-2">
        <Button type="submit" size="xs" disabled={!name.trim() || steps.length === 0 || lines.length === 0}>
          {t("common.save")}
        </Button>
        <Button type="button" size="xs" variant="ghost" onClick={onClose}>
          {t("common.cancel")}
        </Button>
      </div>
    </form>
  );
}
