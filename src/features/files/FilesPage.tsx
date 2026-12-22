import { ChevronRight, FileText, Folder, FolderOpen, KeyRound, RefreshCw } from "lucide-react";
import { useMemo, useState, type KeyboardEvent } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Hint, useRequest } from "@/features/git/files";
import { Places } from "@/features/git/Places";
import { t } from "@/i18n";
import { formatBytes } from "@/lib/format";
import { ipc, type GitPlace } from "@/lib/ipc";
import { languageOf } from "@/lib/language";
import { filesNamed } from "@/lib/mention";
import { visibleLines, visibleText } from "@/lib/tool-calls";
import { cn } from "@/lib/utils";
import { useCurrentProject } from "@/stores/projects";
import { CodeView } from "./CodeView";

/** Most files shown by a search. */
const MAX_FOUND = 100;

interface Kept {
  open: ReadonlySet<string>;
  file: string | null;
}
/** The folders open and the file shown in each place, while another screen is shown. */
const kept = new Map<string, Kept>();

export function FilesPage() {
  const project = useCurrentProject();
  if (!project) return <Hint>{t("files.noProject")}</Hint>;
  return (
    <Places key={project.id} project={project.id}>
      {(place) => <Files key={place.session ?? 0} place={place} />}
    </Places>
  );
}

function Files({ place }: { place: GitPlace }) {
  const id = `${place.project} ${place.session}`;
  const [{ open, file }, setState] = useState<Kept>(() => kept.get(id) ?? { open: new Set(), file: null });
  /** Incremented to read everything again. */
  const [epoch, setEpoch] = useState(0);
  const [search, setSearch] = useState("");
  const change = (next: Kept) => {
    kept.set(id, next);
    setState(next);
  };
  const toggle = (path: string) => {
    const next = new Set(open);
    if (!next.delete(path)) next.add(path);
    change({ open: next, file });
  };
  /** Also opens its folders, for a file found by its name. */
  const show = (path: string) => {
    const next = new Set(open);
    for (let at = path.indexOf("/"); at !== -1; at = path.indexOf("/", at + 1)) next.add(path.slice(0, at));
    change({ open: next, file: path });
    setEpoch((e) => e + 1);
  };
  const part = search.trim().toLowerCase().replaceAll("\\", "/");
  return (
    <div className="flex min-h-0 flex-1">
      <section className="flex w-[300px] shrink-0 flex-col border-r border-border">
        <div className="flex shrink-0 items-center gap-1 border-b border-border p-2">
          <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t("files.search")} aria-label={t("files.search")} className="h-7 text-xs md:text-xs" />
          <Button size="icon-sm" variant="ghost" title={t("files.refresh")} aria-label={t("files.refresh")} onClick={() => setEpoch((e) => e + 1)}>
            <RefreshCw />
          </Button>
        </div>
        <div role="tree" aria-label={t("nav.files")} onKeyDown={moveInTree} className="min-h-0 flex-1 overflow-auto py-1 text-xs">
          {part ? (
            <Found place={place} epoch={epoch} part={part} file={file} onShow={show} />
          ) : (
            <Level place={place} epoch={epoch} path="" depth={1} open={open} file={file} onToggle={toggle} onShow={show} />
          )}
        </div>
      </section>
      <section className="flex min-w-0 flex-1 flex-col">
        {file === null ? <Hint>{t("files.select")}</Hint> : <FileView key={file} place={place} path={file} epoch={epoch} />}
      </section>
    </div>
  );
}

/** Arrows, Home and End, as in the Explorer. Enter and Space press the row. */
function moveInTree(e: KeyboardEvent<HTMLElement>) {
  const rows = [...e.currentTarget.querySelectorAll<HTMLElement>("[role=treeitem]")];
  const at = rows.findIndex((r) => r === document.activeElement);
  if (at === -1) return;
  const row = rows[at];
  const expanded = row.getAttribute("aria-expanded");
  const go = (i: number) => rows[Math.min(Math.max(i, 0), rows.length - 1)].focus();
  if (e.key === "ArrowDown") go(at + 1);
  else if (e.key === "ArrowUp") go(at - 1);
  else if (e.key === "Home") go(0);
  else if (e.key === "End") go(rows.length - 1);
  else if (e.key === "ArrowRight" && expanded) expanded === "true" ? go(at + 1) : row.click();
  else if (e.key === "ArrowLeft" && expanded === "true") row.click();
  else if (e.key === "ArrowLeft") {
    const level = Number(row.ariaLevel);
    let parent = at - 1;
    while (parent > 0 && Number(rows[parent].ariaLevel) >= level) parent--;
    go(parent);
  } else return;
  e.preventDefault();
}

const row = "flex h-6 w-full items-center gap-1.5 pr-2 text-left outline-none hover:bg-accent/60 focus-visible:bg-accent";

function Level({
  path,
  depth,
  ...tree
}: {
  place: GitPlace;
  epoch: number;
  /** Of the folder, empty for the root. */
  path: string;
  depth: number;
  open: ReadonlySet<string>;
  file: string | null;
  onToggle: (path: string) => void;
  onShow: (path: string) => void;
}) {
  const { place, epoch, open, file, onToggle, onShow } = tree;
  const { data, error } = useRequest(() => ipc.filesFolder(place, path || "."), [place, path, epoch]);
  const indent = { paddingLeft: depth * 14 - 6 };
  if (error) return <p className="py-1 pr-2 text-destructive select-text" style={indent}>{error}</p>;
  if (!data) return null;
  return (
    <>
      {data.entries.map((e) => {
        const at = path ? `${path}/${e.name}` : e.name;
        const expanded = e.folder ? open.has(at) : undefined;
        const Icon = expanded ? FolderOpen : e.folder ? Folder : e.secret ? KeyRound : FileText;
        return (
          <div key={e.name} role="none">
            <button
              type="button"
              role="treeitem"
              aria-level={depth}
              aria-expanded={expanded}
              aria-selected={at === file}
              title={e.ignored ? t("files.ignored") : e.secret ? t("files.secret") : undefined}
              onClick={() => (e.folder ? onToggle(at) : onShow(at))}
              className={cn(row, at === file && "bg-primary/10", e.ignored && "text-muted-foreground/70")}
              style={indent}
            >
              <ChevronRight className={cn("size-3 shrink-0 text-muted-foreground transition-transform", expanded && "rotate-90", !e.folder && "invisible")} />
              <Icon className={cn("size-3.5 shrink-0", e.folder ? "text-primary/80" : e.secret ? "text-warn" : "text-muted-foreground", e.ignored && "opacity-60")} />
              <span className="truncate">{visibleText(e.name)}</span>
            </button>
            {expanded && <Level {...tree} path={at} depth={depth + 1} />}
          </div>
        );
      })}
      {data.entries.length === 0 && <p className="py-1 text-muted-foreground" style={indent}>{t("files.empty")}</p>}
      {data.cut && <p className="py-1 pr-2 text-warn" style={indent}>{t("files.folderCut", { n: data.entries.length })}</p>}
    </>
  );
}

/** The files whose path holds what is searched. */
function Found({ place, epoch, part, file, onShow }: { place: GitPlace; epoch: number; part: string; file: string | null; onShow: (path: string) => void }) {
  const { data, error } = useRequest(() => ipc.filesList(place), [place, epoch]);
  const found = useMemo(() => (data ? filesNamed(data.files, part, MAX_FOUND) : []), [data, part]);
  if (error) return <p className="px-2 py-1 text-destructive select-text">{error}</p>;
  if (!data) return <p className="px-2 py-1 text-muted-foreground">{t("chat.filesReading")}</p>;
  return (
    <>
      {found.map((f) => {
        const name = f.slice(f.lastIndexOf("/") + 1);
        return (
          <button key={f} type="button" role="treeitem" aria-level={1} aria-selected={f === file} title={f} onClick={() => onShow(f)} className={cn(row, "pl-2", f === file && "bg-primary/10")}>
            <FileText className="size-3.5 shrink-0 text-muted-foreground" />
            <span className="max-w-[70%] shrink-0 truncate">{visibleText(name)}</span>
            <span className="min-w-0 truncate text-[10px] text-muted-foreground">{visibleText(f.slice(0, -name.length - 1))}</span>
          </button>
        );
      })}
      <p className="px-2 py-1 text-[11px] text-muted-foreground">
        {found.length === 0 && `${t("files.none")} `}
        {found.length === MAX_FOUND && `${t("files.foundCut", { n: MAX_FOUND })} `}
        {data.cut && <span className="text-warn">{t("chat.filesCut", { n: data.files.length })} </span>}
        {t("files.searchHint")}
      </p>
    </>
  );
}

function FileView({ place, path, epoch }: { place: GitPlace; path: string; epoch: number }) {
  const [reveal, setReveal] = useState(false);
  const { data, error } = useRequest(() => ipc.filesRead(place, path, reveal), [place, path, epoch, reveal]);
  const text = useMemo(() => (data?.kind === "text" ? visibleLines(data.text) : ""), [data]);
  const name = path.slice(path.lastIndexOf("/") + 1);
  return (
    <>
      <div className="flex h-11 shrink-0 items-center gap-3 border-b border-border px-3 text-xs">
        <p className="min-w-0 flex-1 truncate font-mono select-text" title={path}>
          <span className="text-muted-foreground">{visibleText(path.slice(0, -name.length))}</span>
          <span className="font-medium">{visibleText(name)}</span>
        </p>
        {data?.kind === "text" && !data.cut && <span className="shrink-0 text-muted-foreground">{t("files.lines", { count: text.split("\n").length })}</span>}
        {data && data.kind !== "secret" && <span className="shrink-0 text-muted-foreground">{formatBytes(data.size)}</span>}
      </div>
      {error ? (
        <Hint>{error}</Hint>
      ) : data?.kind === "binary" ? (
        <Hint>{t("files.binary")}</Hint>
      ) : data?.kind === "secret" ? (
        <div className="flex flex-col items-start gap-2 p-3 text-xs text-muted-foreground">
          <p>{t("files.secretText")}</p>
          <Button size="sm" variant="outline" onClick={() => setReveal(true)}>
            {t("files.reveal")}
          </Button>
        </div>
      ) : (
        data && (
          <>
            {data.cut && <p className="border-b border-border px-3 py-1.5 text-xs text-warn">{t("files.textCut")}</p>}
            {!data.utf8 && <p className="border-b border-border px-3 py-1.5 text-xs text-warn">{t("files.notUtf8")}</p>}
            <CodeView text={text} language={languageOf(path)} />
          </>
        )
      )}
    </>
  );
}
