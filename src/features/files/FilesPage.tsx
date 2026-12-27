import { ChevronRight, ExternalLink, FilePlus, FileText, Folder, FolderOpen, FolderPlus, KeyRound, Pencil, RefreshCw, Trash2 } from "lucide-react";
import { useMemo, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import { Button } from "@/components/ui/button";
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuSeparator, ContextMenuTrigger } from "@/components/ui/context-menu";
import { Input } from "@/components/ui/input";
import { Hint, useRequest } from "@/features/git/files";
import { Places } from "@/features/git/Places";
import { t } from "@/i18n";
import { errorMessage, ipc, type GitPlace } from "@/lib/ipc";
import { filesNamed } from "@/lib/mention";
import { visibleText } from "@/lib/tool-calls";
import { cn } from "@/lib/utils";
import { fileKey, isWithin, useDrafts } from "@/stores/drafts";
import { useCurrentProject } from "@/stores/projects";
import { FileDialog, type Asked, type Kind } from "./FileDialogs";
import { FileView } from "./FileView";
import { foldersOf, keepShown, shownIn, type Kept } from "./shown";

/** Most files shown by a search. */
const MAX_FOUND = 100;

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
  const [{ open, file }, setState] = useState<Kept>(() => shownIn(place));
  /** Incremented to read everything again. */
  const [epoch, setEpoch] = useState(0);
  const [search, setSearch] = useState("");
  const [asked, setAsked] = useState<Asked | null>(null);
  /** The row under the menu, `null` beside the rows. */
  const [pointed, setPointed] = useState<Row | null>(null);
  /** Why the Explorer did not open. */
  const [failure, setFailure] = useState<string | null>(null);
  const tree = useRef<HTMLDivElement>(null);
  /** Where the keyboard goes once the dialog is closed, after a change. */
  const landing = useRef<string | null>(null);
  /** The row that takes the keyboard as soon as it is there, when the tree is read again. */
  const next = useRef<string | null>(null);
  const change = (next: (before: Kept) => Kept) =>
    setState((before) => {
      const after = next(before);
      keepShown(place, after);
      return after;
    });
  const toggle = (path: string) =>
    change(({ open, file }) => {
      const next = new Set(open);
      if (!next.delete(path)) next.add(path);
      return { open: next, file };
    });
  /** Also opens its folders, for a file found by its name. */
  const show = (path: string) => {
    change(({ open }) => ({ open: new Set([...open, ...foldersOf(path)]), file: path }));
    setEpoch((e) => e + 1);
  };
  const rows = () => [...(tree.current?.querySelectorAll<HTMLElement>("[role=treeitem]") ?? [])];
  const done = (from: string | null, to: string | null) => {
    setFailure(null);
    landing.current = to ?? rowAfter(rows().map((r) => r.dataset.path!), from!);
    if (from !== null) {
      const now = (path: string) => (!isWithin(path, from) ? path : to === null ? null : to + path.slice(from.length));
      useDrafts.getState().moved(place, from, to);
      change(({ open, file }) => ({ open: new Set([...open].map(now).filter((p) => p !== null)), file: file && now(file) }));
    } else if (to !== null && asked?.what === "file") return show(to);
    // Where it is now.
    if (to !== null) change(({ open, file }) => ({ open: new Set([...open, ...foldersOf(to)]), file }));
    setEpoch((e) => e + 1);
  };
  const create = (what: "file" | "folder", beside: Row | null) => {
    const folder = !beside ? "" : beside.kind === "folder" ? `${beside.path}/` : beside.path.slice(0, beside.path.lastIndexOf("/") + 1);
    setAsked({ what, path: folder });
  };
  const reveal = (path: string) => {
    setFailure(null);
    ipc.filesReveal(place, path).catch((e) => setFailure(errorMessage(e)));
  };
  const shown: Row | null = file === null ? null : { path: file, kind: "file" };
  const focus = () => {
    const path = landing.current ?? asked?.path.replace(/\/$/, "");
    const row = rows().find((r) => r.dataset.path === path);
    if (row || landing.current === null) (row ?? rows()[0])?.focus();
    else next.current = landing.current;
    landing.current = null;
  };
  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    const row = rowOf(e.target);
    if (row && (e.key === "F2" || e.key === "Delete")) {
      e.preventDefault();
      setAsked({ what: e.key === "F2" ? "rename" : "delete", ...row });
    } else moveInTree(e);
  };
  const part = search.trim().toLowerCase().replaceAll("\\", "/");
  return (
    <div className="flex min-h-0 flex-1">
      <section className="flex w-[18.75rem] shrink-0 flex-col border-r border-border">
        <div className="flex shrink-0 items-center gap-1 border-b border-border p-2">
          <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t("files.search")} aria-label={t("files.search")} className="h-7 text-xs md:text-xs" />
          <Button size="icon-sm" variant="ghost" title={t("files.newFile")} aria-label={t("files.newFile")} onClick={() => create("file", shown)}>
            <FilePlus />
          </Button>
          <Button size="icon-sm" variant="ghost" title={t("files.newFolder")} aria-label={t("files.newFolder")} onClick={() => create("folder", shown)}>
            <FolderPlus />
          </Button>
          <Button size="icon-sm" variant="ghost" title={t("files.refresh")} aria-label={t("files.refresh")} onClick={() => (setFailure(null), setEpoch((e) => e + 1))}>
            <RefreshCw />
          </Button>
        </div>
        <ContextMenu>
          <ContextMenuTrigger asChild>
            <div
              ref={tree}
              role="tree"
              aria-label={t("nav.files")}
              onKeyDown={onKeyDown}
              onContextMenu={(e) => setPointed(rowOf(e.target))}
              className="min-h-0 flex-1 overflow-auto py-1 text-xs"
            >
              {part ? (
                <Found place={place} epoch={epoch} part={part} file={file} next={next} onShow={show} />
              ) : (
                <Level place={place} epoch={epoch} path="" depth={1} open={open} file={file} next={next} onToggle={toggle} onShow={show} />
              )}
            </div>
          </ContextMenuTrigger>
          {/* The dialog takes the keyboard. */}
          <ContextMenuContent onCloseAutoFocus={(e) => asked && e.preventDefault()}>
            <ContextMenuItem onSelect={() => create("file", pointed)}>
              <FilePlus /> {t("files.newFile")}
            </ContextMenuItem>
            <ContextMenuItem onSelect={() => create("folder", pointed)}>
              <FolderPlus /> {t("files.newFolder")}
            </ContextMenuItem>
            {pointed && (
              <>
                <ContextMenuSeparator />
                <ContextMenuItem onSelect={() => reveal(pointed.path)}>
                  <ExternalLink /> {t("files.showInExplorer")}
                </ContextMenuItem>
                <ContextMenuItem onSelect={() => setAsked({ what: "rename", ...pointed })}>
                  <Pencil /> <span className="flex-1">{t("files.renameOrMove")}</span>
                  <span className="ml-4 text-xs text-muted-foreground">F2</span>
                </ContextMenuItem>
                <ContextMenuItem variant="destructive" onSelect={() => setAsked({ what: "delete", ...pointed })}>
                  <Trash2 /> <span className="flex-1">{t("common.delete")}</span>
                  <span className="ml-4 text-xs text-muted-foreground">{t("files.deleteKey")}</span>
                </ContextMenuItem>
              </>
            )}
          </ContextMenuContent>
        </ContextMenu>
        {failure && <p role="alert" className="shrink-0 border-t border-border p-2 text-xs break-words text-destructive select-text">{failure}</p>}
      </section>
      <section className="flex min-w-0 flex-1 flex-col">
        {file === null ? <Hint>{t("files.select")}</Hint> : <FileView key={file} place={place} path={file} epoch={epoch} />}
      </section>
      {asked && <FileDialog place={place} asked={asked} onDone={done} onClose={() => setAsked(null)} onFocus={focus} />}
    </div>
  );
}

interface Row {
  path: string;
  kind: Kind;
}

function rowOf(target: EventTarget): Row | null {
  const row = (target as HTMLElement).closest<HTMLElement>("[role=treeitem]");
  return row && { path: row.dataset.path!, kind: row.dataset.kind as Kind };
}

/** The row that follows `from` and what is in it, or the one before if it is the last. */
function rowAfter(paths: string[], from: string): string | null {
  const at = paths.indexOf(from);
  return paths.slice(at + 1).find((p) => !isWithin(p, from)) ?? paths[at - 1] ?? null;
}

/** Gives the keyboard to the row of `path` if it is the one awaited, unless something else took it meanwhile. */
const takes = (next: RefObject<string | null>, path: string) => (row: HTMLElement | null) => {
  if (!row || next.current !== path) return;
  next.current = null;
  if (document.activeElement === document.body) row.focus();
};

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

function Unsaved() {
  return <span role="img" aria-label={t("files.unsaved")} title={t("files.unsaved")} className="ml-auto size-1.5 shrink-0 rounded-full bg-warn" />;
}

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
  next: RefObject<string | null>;
  onToggle: (path: string) => void;
  onShow: (path: string) => void;
}) {
  const { place, epoch, open, file, next, onToggle, onShow } = tree;
  const { data, error } = useRequest(() => ipc.filesFolder(place, path || "."), [place, path, epoch]);
  const unsaved = useDrafts((s) => s.unsaved);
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
              ref={takes(next, at)}
              type="button"
              role="treeitem"
              data-path={at}
              data-kind={e.link ? "link" : e.folder ? "folder" : "file"}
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
              {unsaved.has(fileKey(place, at)) && <Unsaved />}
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
function Found({ place, epoch, part, file, next, onShow }: { place: GitPlace; epoch: number; part: string; file: string | null; next: RefObject<string | null>; onShow: (path: string) => void }) {
  const { data, error } = useRequest(() => ipc.filesList(place), [place, epoch]);
  const unsaved = useDrafts((s) => s.unsaved);
  const found = useMemo(() => (data ? filesNamed(data.files, part, MAX_FOUND) : []), [data, part]);
  if (error) return <p className="px-2 py-1 text-destructive select-text">{error}</p>;
  if (!data) return <p className="px-2 py-1 text-muted-foreground">{t("chat.filesReading")}</p>;
  return (
    <>
      {found.map((f) => {
        const name = f.slice(f.lastIndexOf("/") + 1);
        return (
          <button key={f} ref={takes(next, f)} type="button" role="treeitem" data-path={f} data-kind="file" aria-level={1} aria-selected={f === file} title={f} onClick={() => onShow(f)} className={cn(row, "pl-2", f === file && "bg-primary/10")}>
            <FileText className="size-3.5 shrink-0 text-muted-foreground" />
            <span className="max-w-[70%] shrink-0 truncate">{visibleText(name)}</span>
            <span className="min-w-0 truncate text-[0.625rem] text-muted-foreground">{visibleText(f.slice(0, -name.length - 1))}</span>
            {unsaved.has(fileKey(place, f)) && <Unsaved />}
          </button>
        );
      })}
      <p className="px-2 py-1 text-[0.6875rem] text-muted-foreground">
        {found.length === 0 && `${t("files.none")} `}
        {found.length === MAX_FOUND && `${t("files.foundCut", { n: MAX_FOUND })} `}
        {data.cut && <span className="text-warn">{t("chat.filesCut", { n: data.files.length })} </span>}
        {t("files.searchHint")}
      </p>
    </>
  );
}
