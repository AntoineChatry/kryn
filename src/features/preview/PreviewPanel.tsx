import { ArrowLeft, ArrowRight, Camera, CircleAlert, ExternalLink, FlaskConical, LoaderCircle, Monitor, MousePointerClick, RotateCw, Smartphone, Tablet, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { openSession } from "@/features/sessions/ActiveSessions";
import { t } from "@/i18n";
import { sessionTitle } from "@/lib/format";
import { useArrangement } from "@/lib/arrangement";
import { errorMessage, ipc, type AttachmentMeta, type PreviewPlace, type PreviewState } from "@/lib/ipc";
import { captureMessage, elementMessage, errorsMessage, readElement, webAddress } from "@/lib/preview-text";
import { cn } from "@/lib/utils";
import { PREVIEW_WIDTHS, usePreview } from "@/stores/preview";
import { useCurrentProject } from "@/stores/projects";
import { useSessions } from "@/stores/sessions";
import { PageTests } from "./PageTests";

const STATE_EVERY_MS = 700;
const PICK_EVERY_MS = 200;
const WIDTH_ICONS = { fit: Monitor, 768: Tablet, 390: Smartphone };

const button = "shrink-0 rounded-md p-1.5 text-muted-foreground hover:bg-accent hover:text-foreground disabled:pointer-events-none disabled:opacity-40";

/** One at a time, in order: a page closed then opened again must not be closed last. */
let last: Promise<unknown> = Promise.resolve();
function inOrder<T>(call: () => Promise<T>): Promise<T> {
  const next = last.then(call, call);
  last = next.catch(() => undefined);
  return next;
}

/** The page is drawn above the interface: a dialog or a menu would be under it. */
const covered = () => [...document.body.children].some((c) => c.id !== "root" && c.getBoundingClientRect().height > 0);

export function PreviewPanel() {
  const project = useCurrentProject();
  return project ? <Preview key={project.id} project={project.id} /> : <p className="p-3 text-muted-foreground">{t("preview.noProject")}</p>;
}

/** Puts this in the message box of a session, if it still exists. */
function give(sessionId: number, text: string, attachments?: AttachmentMeta[]) {
  const session = useSessions.getState().sessions.find((s) => s.id === sessionId);
  if (!session) return;
  useSessions.getState().giveBack(session.id, text, attachments);
  void openSession(session);
}

function Preview({ project }: { project: number }) {
  const url = usePreview((s) => s.urls[project]);
  const { width, setWidth, visit, visits, setOpen } = usePreview();
  const menuSide = useArrangement((s) => s.menuSide);
  /** Where the page goes. */
  const hole = useRef<HTMLDivElement>(null);
  const placed = useRef("");
  const [state, setState] = useState<PreviewState | null>(null);
  const [typed, setTyped] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const [room, setRoom] = useState(0);
  const [capturing, setCapturing] = useState(false);
  const [testing, setTesting] = useState(false);
  const target = useSessions((s) => s.sessions.find((x) => x.id === s.selectedId && x.projectId === project) ?? null);

  const run = useCallback((call: () => Promise<unknown>) => {
    inOrder(call).then(
      () => undefined,
      (e) => setError(errorMessage(e)),
    );
  }, []);

  const measure = useCallback((): PreviewPlace => {
    const r = hole.current!.getBoundingClientRect();
    return { x: r.x, y: r.y, width: r.width, height: r.height };
  }, []);
  const place = useCallback(() => {
    if (!hole.current) return;
    const to = covered() ? null : measure();
    setRoom(Math.round(hole.current.getBoundingClientRect().width));
    const key = JSON.stringify(to);
    if (placed.current === key) return;
    placed.current = key;
    run(() => ipc.previewPlace(to));
  }, [measure, run]);

  // `visits`: the same address asked again.
  useEffect(() => {
    if (!url) return;
    setTyped(null);
    setPicking(false);
    setError(null);
    setState(null);
    run(() => ipc.previewOpen(project, url, measure()));
    placed.current = "";
    place();
  }, [project, url, visits, measure, place, run]);
  useEffect(() => () => void inOrder(ipc.previewClose).catch(() => undefined), []);

  useEffect(() => {
    if (!url) return;
    const size = new ResizeObserver(place);
    size.observe(hole.current!);
    // It can move without changing size: then one of these does.
    for (const id of ["sidebar", "view", "preview"]) {
      const panel = document.getElementById(id);
      if (panel) size.observe(panel);
    }
    const above = new MutationObserver(place);
    above.observe(document.body, { childList: true });
    window.addEventListener("resize", place);
    return () => {
      size.disconnect();
      above.disconnect();
      window.removeEventListener("resize", place);
    };
  }, [url, place, menuSide]);

  useEffect(() => {
    if (!url) return;
    let left = false;
    const read = () => {
      if (!document.hidden) void inOrder(ipc.previewState).then((s) => !left && setState(s), () => {});
    };
    const timer = window.setInterval(read, STATE_EVERY_MS);
    return () => {
      left = true;
      window.clearInterval(timer);
    };
  }, [url, visits]);

  const targetId = target?.id ?? null;
  useEffect(() => {
    if (!picking) return;
    let left = false;
    const stop = () => {
      left = true;
      window.clearInterval(timer);
      void inOrder(() => ipc.previewPick(false)).catch(() => undefined);
    };
    run(() => ipc.previewPick(true));
    const timer = window.setInterval(
      () =>
        void inOrder(ipc.previewPicked).then((answer) => {
          if (left || (typeof answer === "object" && answer !== null && "state" in answer && answer.state === "waiting")) return;
          const element = readElement((answer as { element?: unknown } | null)?.element);
          setPicking(false);
          if (element && targetId !== null) give(targetId, elementMessage(element));
        }, () => {}),
      PICK_EVERY_MS,
    );
    return stop;
  }, [picking, targetId, run]);

  const go = () => {
    const address = webAddress(typed ?? url ?? "");
    if (!address) return setError(t("preview.badAddress"));
    // Not typed: the same address again, maybe with a token that is not stored.
    visit(project, address, typed === null ? null : address);
  };
  const shown = state?.url ?? url ?? "";
  const errors = state?.errors ?? 0;
  const title = target ? sessionTitle(target.title) : "";
  // A message written during an answer leaves without its images.
  const busy = target?.status === "running";
  const capture = async () => {
    if (targetId === null) return;
    setPicking(false);
    setCapturing(true);
    setError(null);
    try {
      // The frame of the choice of an element must not be in it.
      await inOrder(() => ipc.previewPick(false));
      const image = await inOrder(ipc.previewCapture);
      give(targetId, captureMessage(shown, room), [image]);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setCapturing(false);
    }
  };
  const giveErrors = () => {
    if (targetId === null) return;
    run(async () => {
      const list = await ipc.previewErrors();
      if (list.errors.length > 0) give(targetId, errorsMessage(shown, list));
    });
  };
  const move = (to: "back" | "forward" | "reload") => () => {
    setPicking(false);
    run(() => ipc.previewMove(to));
  };
  return (
    <section aria-label={t("preview.title")} className="flex h-full min-w-0 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-0.5 border-b border-border px-1.5">
        <button type="button" className={button} title={t("preview.back")} aria-label={t("preview.back")} disabled={!state?.canGoBack} onClick={move("back")}>
          <ArrowLeft className="size-3.5" />
        </button>
        <button type="button" className={button} title={t("preview.forward")} aria-label={t("preview.forward")} disabled={!state?.canGoForward} onClick={move("forward")}>
          <ArrowRight className="size-3.5" />
        </button>
        <button type="button" className={button} title={t("preview.reload")} aria-label={t("preview.reload")} disabled={!state} onClick={move("reload")}>
          {state?.loading ? <LoaderCircle className="size-3.5 animate-spin" /> : <RotateCw className="size-3.5" />}
        </button>
        <form
          className="min-w-0 flex-1"
          onSubmit={(e) => {
            e.preventDefault();
            go();
          }}
        >
          <input
            value={typed ?? shown}
            autoFocus={!url}
            spellCheck={false}
            aria-label={t("preview.address")}
            placeholder={t("preview.placeholder")}
            title={state?.title || undefined}
            onFocus={(e) => e.target.select()}
            onChange={(e) => setTyped(e.target.value)}
            onBlur={() => typed === shown && setTyped(null)}
            onKeyDown={(e) => e.key === "Escape" && setTyped(null)}
            className="h-7 w-full rounded-md border border-input bg-input/20 px-2 font-mono text-xs outline-none select-text focus:border-ring"
          />
        </form>
        <button
          type="button"
          className={cn(button, picking && "bg-primary/15 text-primary")}
          aria-pressed={picking}
          disabled={!state || !target}
          title={target ? t("preview.pickHint", { title }) : t("preview.noSession")}
          aria-label={t("preview.pick")}
          onClick={() => setPicking(!picking)}
        >
          <MousePointerClick className="size-3.5" />
        </button>
        <button
          type="button"
          className={button}
          disabled={!state || !target || busy || capturing}
          title={!target ? t("preview.noSession") : busy ? t("preview.captureBusy") : t("preview.captureHint", { title })}
          aria-label={t("preview.capture")}
          onClick={() => void capture()}
        >
          {capturing ? <LoaderCircle className="size-3.5 animate-spin" /> : <Camera className="size-3.5" />}
        </button>
        <button
          type="button"
          className={cn(button, "flex items-center gap-1", errors > 0 && "text-destructive hover:text-destructive")}
          disabled={errors === 0 || !target}
          title={errors === 0 ? t("preview.noError") : target ? t("preview.errorsHint", { n: errors, title }) : t("preview.noSession")}
          aria-label={t("preview.errors", { n: errors })}
          onClick={giveErrors}
        >
          <CircleAlert className="size-3.5" />
          {errors > 0 && <span className="text-[0.6875rem] leading-none tabular-nums">{errors > 99 ? "99+" : errors}</span>}
        </button>
        <button type="button" className={cn(button, testing && "bg-primary/15 text-primary")} aria-pressed={testing} title={t("preview.tests.hint")} aria-label={t("preview.tests.title")} onClick={() => setTesting(!testing)}>
          <FlaskConical className="size-3.5" />
        </button>
        {PREVIEW_WIDTHS.map((w) => {
          const Icon = WIDTH_ICONS[w ?? "fit"];
          const name = w === null ? t("preview.fit") : t("preview.width", { n: w });
          return (
            <button key={w ?? "fit"} type="button" className={cn(button, width === w && "text-foreground")} aria-pressed={width === w} title={name} aria-label={name} onClick={() => setWidth(w)}>
              <Icon className="size-3.5" />
            </button>
          );
        })}
        <button type="button" className={button} title={t("preview.browser")} aria-label={t("preview.browser")} disabled={!url} onClick={() => run(() => ipc.openExternal(shown))}>
          <ExternalLink className="size-3.5" />
        </button>
        <button type="button" className={button} title={t("preview.close")} aria-label={t("preview.close")} onClick={() => setOpen(false)}>
          <X className="size-3.5" />
        </button>
      </div>
      {testing && <PageTests project={project} session={target} ready={state !== null} onOpen={(address) => visit(project, address, null)} />}
      {error && <p className="shrink-0 border-b border-border px-3 py-1.5 text-xs text-destructive select-text">{error}</p>}
      {picking && <p className="shrink-0 border-b border-border bg-primary/10 px-3 py-1.5 text-xs">{t("preview.picking")}</p>}
      {width !== null && room > 0 && room < width && (
        <p className="shrink-0 border-b border-border px-3 py-1.5 text-xs text-warn">{t("preview.narrow", { room, n: width })}</p>
      )}
      {url ? (
        <div className="min-h-0 flex-1 bg-muted/40">
          <div ref={hole} className="mx-auto h-full" style={{ maxWidth: width ?? undefined }} />
        </div>
      ) : (
        <p className="p-3 text-xs text-muted-foreground">{t("preview.intro")}</p>
      )}
    </section>
  );
}
