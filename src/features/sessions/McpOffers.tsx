import { Blocks, ChevronLeft, FileText, MessageSquareText } from "lucide-react";
import { Dialog } from "radix-ui";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { errorMessage, ipc, type AttachmentMeta, type McpOffer } from "@/lib/ipc";
import { address, description, fields, label, search, type Offered } from "@/lib/mcp-offers";
import { visibleLines, visibleText } from "@/lib/tool-calls";
import { useMcp } from "@/stores/mcp";

interface Props {
  /** The text of a prompt, for the message being written. */
  onText(text: string): void;
  onAttach(file: AttachmentMeta): void;
  /** Back to the message: Enter then sends it, rather than opening this again. */
  onClosed(): void;
}

/** Prompts and resources of the MCP servers that run: chosen by the user, never by the model. */
export function McpOffers(props: Props) {
  const some = useMcp((s) => s.servers.some((x) => x.state === "ready" && x.offers));
  const [open, setOpen] = useState(false);
  if (!some && !open) return null;
  return (
    <Dialog.Root open={open} onOpenChange={setOpen}>
      <Dialog.Trigger asChild>
        <Button type="button" size="sm" variant="ghost" title={t("mcp.offersHint")}>
          <Blocks /> MCP
        </Button>
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-black/30" />
        <Dialog.Content
          aria-describedby={undefined}
          onCloseAutoFocus={(e) => {
            e.preventDefault();
            props.onClosed();
          }}
          className="fixed top-1/2 left-1/2 z-50 flex max-h-[70vh] w-[560px] max-w-[90vw] -translate-x-1/2 -translate-y-1/2 flex-col gap-2 rounded-xl bg-popover p-4 text-popover-foreground ring-1 ring-foreground/10 outline-none"
        >
          <Dialog.Title className="font-medium">{t("mcp.offersTitle")}</Dialog.Title>
          <Choice {...props} onDone={() => setOpen(false)} />
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function Choice({ onText, onAttach, onDone }: Props & { onDone(): void }) {
  const [offers, setOffers] = useState<McpOffer[] | null>(null);
  const [text, setText] = useState("");
  const [chosen, setChosen] = useState<Offered | null>(null);
  const [values, setValues] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Closed while a server answers: nothing is added to the message any more.
  const shown = useRef(true);
  useEffect(() => {
    shown.current = true;
    ipc.mcpOffers().then(setOffers, (e) => setError(errorMessage(e)));
    return () => void (shown.current = false);
  }, []);

  const take = async (o: Offered, values: Record<string, string>) => {
    setBusy(true);
    setError(null);
    try {
      if (o.kind === "prompt") {
        // An argument left empty is not given.
        const args = Object.fromEntries(Object.entries(values).filter(([, v]) => v !== ""));
        const prompt = await ipc.mcpPrompt(o.server, o.prompt.name, args);
        // The user must see all that they send.
        if (shown.current) onText(visibleLines(prompt));
      } else {
        const file = await ipc.mcpResource(o.server, o.resource.template ? address(o.resource.uri, values) : o.resource.uri);
        if (shown.current) onAttach(file);
      }
      if (shown.current) onDone();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const choose = (o: Offered) => {
    if (fields(o)?.length === 0) return void take(o, {});
    setValues({});
    setError(null);
    setChosen(o);
  };

  const failed = error && <p className="text-xs whitespace-pre-wrap text-destructive select-text">{visibleLines(error)}</p>;
  if (chosen) {
    const asked = fields(chosen) ?? [];
    return (
      <form
        className="flex min-h-0 flex-col gap-2 overflow-auto"
        onSubmit={(e) => {
          e.preventDefault();
          void take(chosen, values);
        }}
      >
        <p className="text-xs text-muted-foreground select-text">
          {visibleText(`${chosen.server} · ${label(chosen)}`)}
          {description(chosen) && ` · ${visibleText(description(chosen))}`}
        </p>
        {asked.map((f, i) => (
          <label key={f.name} className="flex flex-col gap-1 text-xs">
            <span>
              {visibleText(f.name)}
              {!f.required && <span className="text-muted-foreground"> {t("mcp.optional")}</span>}
            </span>
            <Input
              autoFocus={i === 0}
              required={f.required}
              value={values[f.name] ?? ""}
              onChange={(e) => setValues({ ...values, [f.name]: e.target.value })}
              className="select-text"
            />
            {f.description && <span className="text-muted-foreground">{visibleText(f.description)}</span>}
          </label>
        ))}
        {failed}
        <div className="flex gap-2">
          <Button type="submit" size="sm" disabled={busy}>
            {t(chosen.kind === "prompt" ? "mcp.insert" : "mcp.attach")}
          </Button>
          <Button type="button" size="sm" variant="ghost" disabled={busy} onClick={() => (setChosen(null), setError(null))}>
            <ChevronLeft /> {t("mcp.back")}
          </Button>
        </div>
      </form>
    );
  }

  const found = offers && search(offers, text);
  return (
    <>
      <p className="text-xs text-muted-foreground">{t("mcp.offersText")}</p>
      <Input autoFocus value={text} placeholder={t("mcp.search")} aria-label={t("mcp.search")} onChange={(e) => setText(e.target.value)} className="select-text" />
      {failed}
      {offers?.map(
        (o) => o.error && (
          <p key={o.server} className="text-xs text-warn select-text">
            {o.server}: {visibleLines(translateMessage(o.error))}
          </p>
        ),
      )}
      {!offers && !error && <p className="text-xs text-muted-foreground">{t("mcp.offersLoading")}</p>}
      {found?.length === 0 && <p className="text-xs text-muted-foreground">{t("mcp.offersNone")}</p>}
      <ul className="flex min-h-0 flex-col overflow-auto">
        {found?.map((o) => {
          const usable = fields(o) !== null;
          const Icon = o.kind === "prompt" ? MessageSquareText : FileText;
          return (
            <li key={`${o.server} ${o.kind} ${o.kind === "prompt" ? o.prompt.name : o.resource.uri}`}>
              <button
                type="button"
                disabled={busy || !usable}
                title={usable ? undefined : t("mcp.addressHard")}
                onClick={() => choose(o)}
                className="flex w-full items-start gap-2 rounded px-2 py-1.5 text-left text-xs hover:bg-accent focus-visible:bg-accent focus-visible:outline-none disabled:opacity-50"
              >
                <Icon className="mt-0.5 size-3.5 shrink-0 text-muted-foreground" aria-label={t(o.kind === "prompt" ? "mcp.prompt" : "mcp.resource")} />
                <span className="min-w-0 flex-1">
                  <span className="font-medium">{visibleText(label(o))}</span>
                  <span className="line-clamp-2 text-muted-foreground">{visibleText(description(o).replace(/\s+/g, " "))}</span>
                </span>
                <span className="shrink-0 text-muted-foreground">{o.server}</span>
              </button>
            </li>
          );
        })}
      </ul>
      {offers?.some((o) => o.more) && <p className="text-xs text-warn">{t("mcp.offersMore")}</p>}
    </>
  );
}
