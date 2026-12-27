import { ArrowUpFromLine, X } from "lucide-react";
import { useState } from "react";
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
import { t } from "@/i18n";
import { errorMessage, ipc, type GithubProposal } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";
import { Hint, useRequest } from "./files";

interface Draft {
  title: string;
  body: string;
  /** `null`: the main branch of the repository. */
  base: string | null;
  draft: boolean;
}
const EMPTY: Draft = { title: "", body: "", base: null, draft: false };
/** Drafts survive a change of screen, by project, repository and branch. */
const drafts = new Map<string, Draft>();

interface Props {
  project: number;
  repo: string;
  epoch: number;
  /** Asks to send the branch, with the question of the Git screen. */
  onPush(): void;
  /** The pull request made, or the one that was already there. */
  onOpen(number: number): void;
}

/** A pull request from the current branch. */
export function GithubNew(props: Props) {
  const { project, repo, epoch } = props;
  const { data, error } = useRequest<GithubProposal>(() => ipc.githubProposal(project, repo), [project, repo, epoch]);
  if (error) return <Hint>{error}</Hint>;
  if (!data) return <Hint>{t("github.asking")}</Hint>;
  return <Form key={data.branch} {...props} proposal={data} />;
}

function Form({ project, repo, proposal, onPush, onOpen }: Props & { proposal: GithubProposal }) {
  const { branch, head, from, unsent, existing } = proposal;
  const key = `${project} ${repo} ${branch}`;
  const [draft, setDraftState] = useState<Draft>(() => drafts.get(key) ?? EMPTY);
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const setDraft = (d: Draft) => {
    drafts.set(key, d);
    setDraftState(d);
  };
  const base = (draft.base ?? proposal.base).trim();

  if (existing !== null)
    return (
      <div className="flex flex-col items-start gap-2 p-3">
        <p>{t("github.existing", { branch: visibleText(branch), number: existing })}</p>
        <Button size="sm" onClick={() => onOpen(existing)}>{t("github.openIt", { number: existing })}</Button>
      </div>
    );
  const same = head === base;
  if (same && draft.base === null)
    // Usual when nothing was started yet: the main branch is the current one.
    return <Hint>{t("github.onMain", { branch: visibleText(branch) })}</Hint>;

  const send = (
    <Button type="button" size="xs" variant="outline" disabled={busy} onClick={onPush}>
      <ArrowUpFromLine /> {t("git.push")}…
    </Button>
  );
  const create = async () => {
    if (head === null) return;
    setConfirming(false);
    setBusy(true);
    setError(null);
    try {
      const { number } = await ipc.githubPullCreate(project, repo, { ...draft, base, head, unsent });
      drafts.delete(key);
      onOpen(number);
    } catch (e) {
      setError(errorMessage(e));
      setBusy(false);
    }
  };
  const facts: [string, string][] = [
    [t("github.repository"), repo],
    [t("github.from"), head === null ? branch : from !== null && from !== repo ? `${from}: ${head}` : head],
    [t("github.into"), base],
  ];
  return (
    <form
      className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto p-3 text-xs"
      onSubmit={(e) => {
        e.preventDefault();
        setConfirming(true);
      }}
    >
      <h2 className="text-sm font-medium">{t("github.newTitle", { branch: visibleText(branch) })}</h2>
      {head === null ? (
        <div className="flex items-center gap-2 text-warn">
          <span className="min-w-0 flex-1">{t("github.notSent", { count: unsent, branch: visibleText(branch) })}</span>
          {send}
        </div>
      ) : unsent > 0 ? (
        <div className="flex items-center gap-2 text-warn">
          <span className="min-w-0 flex-1">{t("github.unsent", { count: unsent })}</span>
          {send}
        </div>
      ) : (
        <p className="text-muted-foreground">{t("github.allSent")}</p>
      )}
      <label className="flex flex-col gap-1">
        {t("github.title")}
        <Input value={draft.title} maxLength={256} disabled={busy} onChange={(e) => setDraft({ ...draft, title: e.target.value })} className="select-text" />
      </label>
      <label className="flex flex-col gap-1">
        {t("github.body")}
        <textarea
          value={draft.body}
          rows={8}
          disabled={busy}
          onChange={(e) => setDraft({ ...draft, body: e.target.value })}
          className="resize-y rounded-md border border-input bg-input/20 px-2 py-1.5 text-[0.8125rem] outline-none select-text focus:border-ring"
        />
      </label>
      <label className="flex flex-col gap-1">
        {t("github.target")}
        <Input
          value={draft.base ?? proposal.base}
          disabled={busy}
          onChange={(e) => setDraft({ ...draft, base: e.target.value })}
          className="font-mono select-text"
        />
      </label>
      {same && <p className="text-warn">{t("github.sameBranch")}</p>}
      <label className="flex items-center gap-2">
        <input
          type="checkbox"
          className="accent-primary"
          checked={draft.draft}
          disabled={busy}
          onChange={(e) => setDraft({ ...draft, draft: e.target.checked })}
        />
        {t("github.asDraft")}
      </label>
      {error && (
        <div className="flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 px-2 py-1.5 text-destructive">
          <pre className="max-h-40 min-w-0 flex-1 overflow-auto font-mono whitespace-pre-wrap select-text">{error}</pre>
          <button type="button" onClick={() => setError(null)} title={t("common.close")}>
            <X className="size-3.5" />
          </button>
        </div>
      )}
      <Button type="submit" size="sm" className="self-start" disabled={busy || head === null || same || !base || !draft.title.trim()}>
        {busy ? t("github.creating") : t("github.create")}
      </Button>

      <AlertDialog open={confirming} onOpenChange={setConfirming}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t(draft.draft ? "github.confirmDraft" : "github.confirm")}</AlertDialogTitle>
            <AlertDialogDescription>{t("github.confirmText")}</AlertDialogDescription>
          </AlertDialogHeader>
          <div className="flex min-w-0 flex-col gap-2 text-xs">
            <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5">
              {facts.map(([name, value]) => (
                <div key={name} className="contents">
                  <dt className="text-muted-foreground">{name}</dt>
                  <dd className="font-mono break-all">{visibleText(value)}</dd>
                </div>
              ))}
            </dl>
            {unsent > 0 && <p className="text-warn">{t("github.unsent", { count: unsent })}</p>}
            <p className="font-medium break-words select-text">{visibleText(draft.title.trim())}</p>
            {draft.body.trim() && (
              <pre className="max-h-40 overflow-auto rounded-md bg-accent/40 p-2 whitespace-pre-wrap select-text">{draft.body}</pre>
            )}
          </div>
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction onClick={() => void create()}>{t("github.create")}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </form>
  );
}
