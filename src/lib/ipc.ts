// Typed wrappers around Tauri commands. One function per backend command
// (docs/DESIGN.md §4.8). Never call `invoke` directly from components.
import { Channel, invoke } from "@tauri-apps/api/core";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";

/** Error shape returned by every failing command (CoreError serialization). */
export interface AppError {
  code: string;
  message: string;
}

/** What stays if a conversation starts again from a message: what was done on the disk. */
export interface LeftBehind {
  messages: number;
  changes: number;
  /** Calls among them that Kryn can undo. */
  undoable: number;
  commands: number;
  commits: number;
}

/** What an agent did in the page of the web preview; `element` is described by the page. */
export interface PageStep {
  action: "click" | "fill" | "press" | "scroll" | "accept" | "dismiss" | "file";
  site: string;
  element: string | null;
  frameOf: string | null;
  value: string | null;
  /** Address of the page before it; `null`: not known. */
  page: string | null;
}

export interface NewPageTest {
  name: string;
  address: string;
  steps: PageStep[];
  /** Texts the page must show at the end. */
  expected: string[];
  /** What the browser keeps for its sites is erased first, sign-ins included. */
  fresh: boolean;
}

export interface PageTest extends NewPageTest {
  id: number;
  projectId: number;
}

export interface PageTestDraft {
  address: string;
  steps: PageStep[];
  /** Lines that the page shows since. */
  suggestions: string[];
}

export interface PageReplay {
  passed: boolean;
  failure: {
    /** From 0; `null`: before the first one; the number of steps: once all are done. */
    step: number | null;
    why: "notLoaded" | "notMoved" | "silent" | "changed" | "already" | "elsewhere" | "closed" | "notFound" | "several" | "asks" | "asksNothing" | "file" | "refused" | "missing" | "stopped";
    detail: string | null;
    missing: string[];
  } | null;
  durationMs: number;
}

/** Command that checks a project (tests, build…), chosen by the user. */
export interface ProjectCheck {
  check: { command: string; timeoutS: number } | null;
  /** A usual command for this kind of project, when none is chosen. */
  suggestion: string | null;
  defaultTimeoutS: number;
}

export interface CheckRun {
  command: string;
  passed: boolean;
  ending: "exited" | "timedOut" | "stopped";
  exitCode: number | null;
  durationMs: number;
  /** Beginning and end of the output, if it is long. */
  output: string;
}

/** A model that takes over when the one before makes no progress, or used its fixes. */
export interface RelayStep {
  providerId: number;
  model: string;
}

/** "Until it passes": the check runs after each answer, and its failure goes back to the agent. */
export interface CheckLoop {
  sessionId: number;
  /** `null`: only tests of the page. */
  check: { command: string; timeoutS: number } | null;
  /** Played after the command, as they were when the loop started. */
  pageTests: PageTest[];
  state: "answering" | "checking" | "passed" | "limitReached" | "stuck" | "stopped" | "failed";
  /** Failures given so far to the model at work, `maxFixes` at most for each. */
  fixes: number;
  maxFixes: number;
  /** Those given to the models before it. */
  earlierFixes: number;
  relay: RelayStep[];
  /** How many of `relay` took over: 0, the model of the session is at work. */
  taken: number;
  result: CheckRun | null;
  /** Last test of the page played. */
  page: { test: PageTest; result: PageReplay } | null;
  error: string | null;
  /** Tests and settings of tests the agent changed meanwhile. */
  testsChanged: string[];
}

/** What must pass: the command of the project first, then tests of its page. */
export interface LoopChoice {
  command: boolean;
  pageTests: number[];
}

/** Of the messages to the agent, completed by the engine. */
export interface LoopTexts {
  message: string;
  exitCode: string;
  timedOut: string;
  takeOver: string;
  page: string;
  pageStart: string;
  pageStep: string;
  pageEnd: string;
  pageShown: string;
  whys: Record<string, string>;
}

export function errorMessage(e: unknown): string {
  if (e && typeof e === "object" && "message" in e) return translateMessage(String((e as AppError).message));
  return String(e);
}

export interface VaultItem {
  reference: string;
  /** Address of the only server it is given to; `null` for a local program. */
  to: string | null;
  /** Seconds since 1970. */
  savedAt: number;
  usedBy: { kind: "provider" | "value" | "signIn"; name: string; value: string | null } | null;
}

export type KeyPlace = "keychain" | "file";

export interface VaultStatus {
  keyPlace: KeyPlace | null;
  /** The key is in both places. */
  unfinished: boolean;
  keychain: boolean;
  error: string | null;
  /** No key opens it: only a new vault helps. */
  lost: boolean;
  items: VaultItem[];
}

export interface AppStatus {
  version: string;
  dataDir: string;
  storageError: string | null;
  /** A backup took the place of the data at this start. */
  restored: Restored | null;
  /** Why the one asked for did not. */
  restoreError: string | null;
  /** Why a new version of Kryn opened the data without saving it first. */
  unsaved: string | null;
}

export interface Restored {
  createdAt: string;
  /** What was there before: a backup if `readable`, else the folder of the files. */
  before: string;
  readable: boolean;
}

/** Backup made once a day while Kryn is open. */
export interface AutoBackup {
  on: boolean;
  folder: string;
  /** Not the usual folder. */
  chosen: boolean;
  last: { at: string; path: string } | null;
  /** Why the last one failed. */
  error: string | null;
}

export interface BackupInfo {
  createdAt: string;
  version: string;
  projects: number;
  sessions: number;
}

export interface EventRecord {
  id: number;
  ts: string;
  session_id: string | null;
  kind: string;
  payload: unknown;
}

/** Load of the computer. `null`: not measured. */
export interface Load {
  /** Percent since the previous measure. */
  cpu: number | null;
  memoryUsed: number | null;
  memoryTotal: number | null;
  gpus: { name: string; usage: number | null; memoryUsed: number | null; memoryTotal: number }[];
}

export interface ModelUse {
  provider: string;
  model: string;
  requests: number;
  errors: number;
  /** Tokens, as told by the server; `null` if it does not say. */
  input: number | null;
  cached: number | null;
  output: number | null;
  /** Requests without these figures although they did not fail. */
  uncounted: number;
  tokensPerSecond: number | null;
  toolCalls: number;
  last: string;
}

export type LogSource = "answer" | "tool" | "event";

export interface LogPosition {
  ts: string;
  source: LogSource;
  id: number;
}

export interface LogEntry extends LogPosition {
  problem: boolean;
  /** Model, tool, or kind of event. */
  name: string;
  provider: string | null;
  session: { id: number; projectId: number | null; title: string } | null;
  status: "done" | "error" | "denied" | "cancelled" | "interrupted" | null;
  error: string | null;
  /** See `ToolCall`. */
  target: string | null;
  durationMs: number | null;
  input: number | null;
  output: number | null;
  payload: unknown;
}

export interface LogFilter {
  source: LogSource | null;
  problems: boolean;
  before: LogPosition | null;
}

export interface Project {
  id: number;
  name: string;
  path: string;
  createdAt: string;
  lastOpenedAt: string | null;
  /** Typed in a terminal opened in each new copy of the project. */
  setupCommand: string | null;
  /** Proposed first for a new session; `null`: the assistant. */
  preferredAgentId: number | null;
  /** Proposed instead of the default model. */
  preferredModel: { providerId: number; model: string } | null;
  /** Its text only goes to models of this computer or the local network. */
  localOnly: boolean;
}

/** What can be launched in a terminal of the project. */
export interface RunCommands {
  /** Written by the user. */
  own: string[];
  found: { command: string; script: string | null }[];
  /** Why the environment of `.kryn/project.toml` will not be applied. */
  note: string | null;
}

export interface Template {
  name: string;
  description: string;
  text: string;
}

export interface Templates {
  templates: Template[];
  /** Files left out, and why. */
  skipped: string[];
}

/** Instructions for one kind of work, that the agents load when they need them. */
export interface SkillInfo {
  /** From the folder of the user or of the project. */
  folder: string;
  name: string;
  description: string;
  /** Used only when the user names it. */
  manual: boolean;
  /** Turned on; of a project: approved as it is now. */
  on: boolean;
  /** Of a project: a file has changed since it was approved. */
  changed: boolean;
  /** Another one that is on has this name and is used. */
  replaced: boolean;
  /** Of a project: why it cannot be approved. */
  problem: string | null;
}

export interface Skills {
  own: SkillInfo[];
  project: SkillInfo[];
  /** Folders left out, and why. */
  skipped: string[];
}

export interface SkillText {
  path: string;
  text: string;
  /** Its other files. */
  files: { path: string; size: number }[];
  more: boolean;
  /** Of a project, to approve exactly this. */
  fingerprint: string | null;
}

export interface RepoStatus {
  toplevel: string;
  branch: string | null;
  head: string | null;
  upstream: string | null;
  ahead: number | null;
  behind: number | null;
  changed: number;
  conflicted: number;
  untracked: number;
}

/** A push or a pull. */
export interface GitExchanged {
  branch: string;
  /** "origin/main". */
  upstream: string;
  /** Commits sent or brought. */
  commits: number;
  /** "proposed": both sides have new commits, nothing was done; "conflicts": the merge waits. */
  merge: "none" | "proposed" | "done" | "conflicts";
}

export type GitStatus =
  | { state: "unavailable"; reason: string }
  | { state: "notARepo" }
  | ({ state: "repo" } & RepoStatus);

/** "openai": OpenAI-compatible servers; "responses": OpenAI itself; "chatgpt": OpenAI with the ChatGPT plan of the user. */
export type ProviderKind = "ollama" | "openai" | "responses" | "anthropic" | "google" | "antigravity" | "chatgpt";

/** Never a token. */
export interface ChatgptAccount {
  signedIn: boolean;
  email: string | null;
  /** Kryn may use the plan. */
  plan: boolean;
  /** First time that the plan is in use. */
  first: boolean;
}

export interface ProviderConfig {
  id: number;
  kind: ProviderKind;
  name: string;
  baseUrl: string;
  hasSecret: boolean;
  enabled: boolean;
  createdAt: string;
  /** Answers at the same time, `null`: the default. */
  maxParallel: number | null;
  /** On this computer or the local network. */
  local: boolean;
}

export interface ProviderInput {
  id: number | null;
  kind: ProviderKind;
  name: string;
  baseUrl: string;
  enabled: boolean;
  maxParallel: number | null;
}

export interface Health {
  ok: boolean;
  version: string | null;
  modelCount: number | null;
  latencyMs: number;
  error: string | null;
}

export type ModelKind = "chat" | "embedding" | "other" | "unknown";

export interface ModelInfo {
  id: string;
  displayName: string | null;
  kind: ModelKind;
  contextLength: number | null;
  supportsTools: boolean | null;
  /** Choice of the user, which prevails over what the server declares. */
  toolsSetting: boolean | null;
  supportsVision: boolean | null;
  /** Run by another server than the one that offers it (cloud models of Ollama). */
  remote: boolean;
  loaded: boolean | null;
  sizeBytes: number | null;
  details: string | null;
  note: string | null;
}

export interface LoadedModel {
  id: string;
  sizeBytes: number | null;
  vramBytes: number | null;
  contextLength: number | null;
}

export interface ProviderRuntime {
  id: number;
  name: string;
  reachable: boolean;
  error: string | null;
  loaded: LoadedModel[] | null;
}

export interface Session {
  id: number;
  /** `null`: a conversation without a project, so without a folder. */
  projectId: number | null;
  title: string;
  providerId: number;
  providerName: string;
  model: string;
  status: "idle" | "running" | "error" | "cancelled" | "interrupted";
  createdAt: string;
  updatedAt: string;
  /** Running, but a tool call waits for the user's decision. */
  awaiting: boolean;
  permissionLevel: PermissionLevel;
  /** Copy made at the creation; `null`: the general assistant, with every tool. */
  agent: SessionAgent | null;
  /** Its own copy of the project; `null`: it works in the project folder. */
  worktree: Worktree | null;
  /** Without agent: the tools it has of those chosen for the assistant. */
  mcpTools: string[];
  /** Of an agent asked by another one: the session of the list it works for. */
  rootId: number | null;
  /** First in the list. */
  pinned: boolean;
  /** Hidden under the list, until taken back. */
  archived: boolean;
  /** Asleep until this time (UTC, ISO 8601), then back with a notification. */
  snoozedUntil: string | null;
  /** Held by Antigravity: it has its own tools, rules and history. */
  antigravity: boolean;
}

/** What is left of a limit of the account of the user, from 0 to 1. */
export interface AgyQuota {
  group: string;
  window: string | null;
  remaining: number;
  resetsAt: string | null;
}

export type AgentRole = "planner" | "coder" | "reviewer" | "debugger" | "researcher" | "tester" | "custom";

export interface AgentSpec extends AgentLook {
  name: string;
  role: AgentRole;
  /** Empty: the interface describes the role. */
  description: string;
  systemPrompt: string;
  /** Model proposed for its sessions: both or none. */
  providerId: number | null;
  model: string | null;
  /** Tools of Kryn, then those of MCP servers (`server__tool`). */
  tools: string[];
  permissionLevel: PermissionLevel;
}

/** How an agent is shown; each `null` comes from its role. */
export interface AgentLook {
  /** Name of a Lucide icon among `AGENT_ICONS`. */
  icon: string | null;
  /** "#rrggbb". */
  color: string | null;
  /** PNG as a data URL, in place of the icon. */
  image: string | null;
}

export interface Agent extends AgentSpec {
  id: number;
  /** Role of the preset it comes from; `null` for an agent of the user. */
  preset: AgentRole | null;
}

/** Model proposed for a type of task: the role of the agent that does it. */
export interface Route {
  role: AgentRole;
  providerId: number;
  model: string;
}

export type SessionAgent = Pick<Agent, "id" | "name" | "role" | "systemPrompt" | "tools"> & Partial<AgentLook>;

/** What the agent may do in a session. */
export type PermissionLevel = "readonly" | "confirm" | "edits" | "auto" | "autonomous";

/** Copy of the project of a session: a Git worktree. */
export interface Worktree {
  path: string;
  top: string;
  branch: string;
  base: string;
}

export interface Leftover {
  projectId: number;
  worktree: Worktree;
  state: WorktreeState;
}

export interface WorktreeState {
  missing: boolean;
  /** Files not committed. */
  changes: number;
  /** Files and folders ignored by Git. */
  ignored: string[];
  /** Commits that only its branch has. */
  commits: number;
  /** Commits on no branch. */
  loose: number;
  submodules: boolean;
  /** The repository of the project cannot be read: the files stay where they are. */
  unreachable: boolean;
}

/** The folder of a project, or the copy of one of its sessions. */
export interface GitPlace {
  project: number;
  session: number | null;
}

/** Folder outside a project that its agents can reach. */
export interface ProjectFolder {
  id: number;
  path: string;
  /** Otherwise only read. */
  canWrite: boolean;
}

export interface AllowedCommand {
  id: number;
  /** Program, then its arguments. */
  command: string[];
}

/** `.kryn/project.toml` of a project: environment of its commands. */
export interface ProjectFileStatus {
  content: string | null;
  /** This exact content was approved by the user. */
  approved: boolean;
  /** Why the file cannot be applied, even approved. */
  error: string | null;
  /** Folders of the environment inside the project: their programs come with it. */
  inside: string[];
}

export interface DiffLine {
  kind: "add" | "del" | "context" | "gap";
  old: number | null;
  new: number | null;
  /** For a gap: the number of unchanged lines not shown. */
  text: string;
  ending: "lf" | "crlf" | "cr" | "none";
}

export interface FileDiff {
  path: string;
  created: boolean;
  /** Not a text: `lines` is empty. */
  binary: boolean;
  added: number;
  removed: number;
  /** Line endings are mixed or unusual: show them. */
  endingsMatter: boolean;
  lines: DiffLine[];
}

export interface GitChange {
  /** Relative to the root of the repository. */
  path: string;
  /** Name before a rename. */
  oldPath: string | null;
  kind: "added" | "modified" | "deleted" | "renamed" | "untracked" | "conflicted";
  /** Probably holds secrets. */
  sensitive: boolean;
}

/** `total`: more than `files` when there are too many to show. */
export interface GitChanges {
  files: GitChange[];
  total: number;
  /** During a merge: the first line of its message. */
  merging: string | null;
}

/** A file that differs between two commits. Lines: `null` if it is not text. */
export interface GitChangedFile extends GitChange {
  added: number | null;
  removed: number | null;
}

/** All that was done in the copy of a session, between two commits. */
export interface GitWork {
  from: string;
  to: string;
  files: GitChangedFile[];
  total: number;
  /** The current branch of the project has all of it. */
  merged: boolean;
}

/** What merging the work of some sessions into the project would do. */
export interface MergePreview {
  branch: string;
  /** Last commit of the project. */
  head: string;
  /** Commit that would be merged. */
  work: string;
  /** Files after the merge; `null` if there is a conflict. */
  result: string | null;
  files: GitChangedFile[];
  total: number;
  conflicts: string[];
  /** Files of the project that the merge would replace. */
  inTheWay: string[];
  /** The project already has all of it. */
  done: boolean;
}

export interface GitCommit {
  hash: string;
  short: string;
  author: string;
  date: string;
  /** "HEAD -> main", "tag: v1"… */
  refs: string[];
  subject: string;
}

export interface GitCommitDetail extends GitChanges {
  message: string;
}

export interface GitBranch {
  name: string;
  current: boolean;
  upstream: string | null;
  date: string;
  subject: string;
}

export interface GitDiff {
  diff: FileDiff;
  deleted: boolean;
  binary: boolean;
  /** "100644 → 100755" */
  mode: string | null;
  /** Blocks of changes: lines `start..end` of `diff.lines`. */
  hunks: GitHunk[];
}

export interface GitHunk {
  /** Changes with the text of the block. */
  id: string;
  start: number;
  end: number;
}

export type GithubCheckState = "passed" | "pending" | "failed";

/** `more`: there are others. */
export interface GithubListed<T> {
  items: T[];
  more: boolean;
}

export interface GithubPull {
  number: number;
  title: string;
  author: string;
  /** "branch", or "owner:branch" from a fork. */
  head: string;
  base: string;
  draft: boolean;
  updatedAt: string;
  /** All the checks together, `null` when there is none. */
  checks: GithubCheckState | null;
}

export interface GithubRemark {
  kind: "comment" | "review" | "line";
  author: string;
  date: string;
  body: string;
  /** Of a review: "APPROVED", "CHANGES_REQUESTED"… */
  state: string | null;
  path: string | null;
  line: number | null;
}

interface GithubTalk {
  body: string;
  /** "OPEN", "CLOSED" or "MERGED". */
  state: string;
  url: string;
  createdAt: string;
  /** Comments and reviews, oldest first. */
  remarks: GithubRemark[];
  /** Older ones left out. */
  older: number;
}

export interface GithubPullDetail extends GithubPull, GithubTalk {
  changedFiles: number;
  checkList: { name: string; state: GithubCheckState }[];
  /** The first 100. */
  files: { path: string; added: number; removed: number }[];
  /** Only the last comments on lines were read. */
  linesCut: boolean;
  /** Why the comments on lines could not be read. */
  linesError: string | null;
}

export interface GithubPullDiff {
  file: GitChange;
  changes: GitDiff;
}

export interface GithubIssue {
  number: number;
  title: string;
  author: string;
  labels: string[];
  updatedAt: string;
}

export interface GithubIssueDetail extends GithubIssue, GithubTalk {}

/** What a pull request from the current branch would hold. */
export interface GithubProposal {
  branch: string;
  /** What GitHub calls it, `null` if it was never sent. */
  head: string | null;
  /** The repository it was sent to. */
  from: string | null;
  /** Main branch of the repository. */
  base: string;
  /** Commits that are only here. */
  unsent: number;
  /** Number of the open pull request of this branch. */
  existing: number | null;
}

/** `head`, `unsent`: as shown to the user. */
export interface GithubNewPull {
  title: string;
  body: string;
  base: string;
  draft: boolean;
  head: string;
  unsent: number;
}

/** Only these blocks of a modified file are committed. */
export interface GitPartial {
  path: string;
  hunks: string[];
}

export interface AttachmentMeta {
  name: string;
  path: string;
  size: number;
  /** Of an image: its media type. */
  mime?: string;
  /** Length of the text taken from a document. */
  text?: number;
}

/** Generation parameters of a model. Absent field = not sent, the server's default applies. */
export interface ModelParams {
  temperature?: number;
  topP?: number;
  maxTokens?: number;
  /** Ollama only. */
  numCtx?: number;
  /** Client-side idle timeout (s); 300 when absent. */
  timeoutSecs?: number;
  /** Offer tools to the model, whatever the server declares. */
  tools?: boolean;
  reasoning?: Reasoning;
}

/** From none to the most. */
export const REASONING = ["none", "low", "medium", "high", "xhigh", "max"] as const;
export type Reasoning = (typeof REASONING)[number];

export type ExportFormat = "markdown" | "json";

export interface Metrics {
  promptTokens: number | null;
  completionTokens: number | null;
  /** Part of `promptTokens` read from the cache of the provider; absent if it does not say. */
  cachedTokens?: number;
  /** Part of `promptTokens` written to this cache. */
  cacheWriteTokens?: number;
  firstTokenMs: number | null;
  totalMs: number;
  loadMs: number | null;
  tokensPerSecond: number | null;
  throughputSource: "server" | "measured" | null;
  finishReason: string | null;
  /** Parameters sent for this answer (absent: none set). */
  params?: ModelParams;
  /** Id of the summary this answer started from (absent: none). */
  summary?: number;
}

export interface ToolCall {
  id: number;
  messageId: number;
  callId: string;
  tool: string;
  /** As written by the model; a string if it was not valid JSON. */
  args: unknown;
  /** Same as text, exact, while the user is asked about a call to an MCP server. */
  argsText?: string;
  /** `null` when the call was invalid. */
  risk: "read" | "write" | "execute" | "critical" | null;
  decision: "allow" | "deny" | null;
  status: "pending" | "awaiting" | "running" | "done" | "error" | "denied" | "cancelled" | "interrupted";
  result: string | null;
  startedAt: string | null;
  endedAt: string | null;
  /** Path relative to the project, or command (see `parseCommand`). */
  target: string | null;
  /** Why the user was asked. */
  reason: string | null;
  scope: "once" | "session" | "masked" | null;
  /** Address of the server the user was asked about. */
  destination: string | null;
  /** The values can be hidden (environment file). */
  maskable: boolean;
  /** This change was written, or may have been, and its versions are kept. */
  undoable: boolean;
  undoneAt: string | null;
  /** Files of the project that changed during a call to an MCP server, by it or not. */
  files: { path: string; kind: "created" | "changed" | "deleted"; /** It can be put back. */ kept: boolean }[];
  /** `false`: the files could not be followed, what changed is not known. */
  copied: boolean | null;
  /** Since when the result is no longer sent to the model, to make room. */
  removedAt: string | null;
  /** Images given by an MCP server with the result. */
  images: number;
  /** Conversation of the agent asked by this call (`ask_agent`). */
  askedSession: number | null;
  /** The model that let this command run without asking (Auto level), and why. */
  review: { model: string; reason: string } | null;
}

export interface ToolInfo {
  name: "list_dir" | "read_file" | "search_code" | "edit_file" | "write_file" | "move_file" | "delete_file" | "run_command" | "git_diff" | "git_commit" | "ask_agent" | "web_preview" | "web_preview_act" | "read_web_page" | "search_web" | "use_skill" | "propose_plan";
  risk: "read" | "write" | "execute" | "critical";
  description: null;
}

/** Tool of an MCP server, described by it. */
export interface ExternalToolInfo {
  name: string;
  risk: "execute";
  description: string;
}

export interface McpTool {
  /** For the model: `server__tool`. */
  name: string;
  original: string;
  description: string;
  /** `false`: model providers would refuse its name or its arguments. */
  usable: boolean;
}

export interface McpServer {
  id: number;
  name: string;
  /** Remote server; `null`: program of this computer. */
  url: string | null;
  command: string;
  args: string[];
  /** Names of the environment variables, or of the HTTP headers: the values are never sent back. */
  env: string[];
  enabled: boolean;
  /** Tools of its last start. */
  tools: McpTool[];
  state: "stopped" | "starting" | "ready" | "failed";
  error: string | null;
  /** What it wrote on its error output. */
  log: string;
  signedIn: boolean;
  /** Whether it has prompts or resources, while it runs. */
  offers: boolean;
}

export interface McpPrompt {
  name: string;
  title: string | null;
  description: string;
  arguments: { name: string; description: string; required: boolean }[];
}

export interface McpResource {
  /** With variables (`{name}`) if it is a template. */
  uri: string;
  name: string;
  title: string | null;
  description: string;
  template: boolean;
}

/** What a server offers to the user. */
export interface McpOffer {
  server: string;
  prompts: McpPrompt[];
  resources: McpResource[];
  /** It has more than what is listed. */
  more: boolean;
  error: string | null;
}

export interface McpInput {
  id: number | null;
  name: string;
  url: string | null;
  command: string;
  args: string[];
  /** `null`: keep the stored value. */
  env: { name: string; value: string | null }[];
  enabled: boolean;
}

export type ToolAnswer = "once" | "session" | "project" | "masked" | "deny";

export interface Message {
  id: number;
  sessionId: number;
  role: "user" | "assistant";
  content: string;
  reasoning: string | null;
  attachments: AttachmentMeta[];
  status: "streaming" | "done" | "cancelled" | "error" | "interrupted";
  error: string | null;
  providerName: string | null;
  model: string | null;
  metrics: Metrics | null;
  createdAt: string;
  finishedAt: string | null;
  toolCalls: ToolCall[];
  /** Of an answer: the agent chosen for it with `@name`; `null`: that of the session. */
  agent: Pick<Agent, "id" | "name"> | null;
}

export type SessionEvent =
  | { type: "status"; sessionId: number; status: Session["status"] }
  /** A running session waits for other answers of its provider to end, or no longer does. */
  | { type: "queued"; sessionId: number; queued: boolean }
  /** Its provider refused for now, for this `error`: asked again in so many seconds. `null`: it no longer waits. */
  | { type: "retry"; sessionId: number; seconds: number | null; error: string }
  /** Messages written meanwhile that the turn did not take (stopped, failed): given back. */
  | { type: "unsent"; sessionId: number; text: string }
  | { type: "message"; sessionId: number; message: Message }
  | {
      type: "delta";
      sessionId: number;
      messageId: number;
      textOffset: number;
      text: string;
      reasoningOffset: number;
      reasoning: string;
    }
  /** All that the command of a call has displayed so far. */
  | { type: "output"; sessionId: number; callId: number; text: string }
  | { type: "failed"; sessionId: number; error: string };

/** Where the page of the preview is shown, in pixels of the interface. */
export interface PreviewPlace {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface PreviewState {
  url: string;
  title: string;
  loading: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  /** Errors of its console since it was loaded. */
  errors: number;
}

/** Written by the page. `place`: address, line and column. */
export interface PageErrors {
  errors: { text: string; place: string; times: number }[];
  /** Others, not kept. */
  more: number;
}

/** While a question asked beside a session is being answered. */
export type SideEvent = { type: "queued"; queued: boolean } | { type: "retry"; seconds: number | null; error: string } | { type: "thinking" } | { type: "text"; text: string };

/** `destination`: address of the server that answered, the only one to get the answer back. */
export interface SideExchange {
  question: string;
  answer: string;
  destination: string;
}

/** What a side question or a summary used, kept without its text; no `metrics`: it failed. */
export type SideUse = Pick<Message, "providerName" | "model" | "metrics"> & { kind: "question" | "summary" };

/** The user gave a session the tools chosen for the assistant since: told to the model with the next message. */
export interface ToolUpdate {
  id: number;
  /** Last message of the session then. */
  after: number;
  added: string[];
  removed: string[];
}

/** Sent to the model in place of the messages up to `upTo`, only to the server that wrote it. */
export interface Summary {
  id: number;
  sessionId: number;
  upTo: number;
  /** Last message read to write it. */
  readTo: number;
  text: string;
  destination: string;
  providerName: string;
  model: string;
  /** Tokens of the whole conversation, before. */
  promptTokens: number | null;
  createdAt: string;
}

export interface SideAnswer {
  text: string;
  destination: string;
  /** The model called a tool: not run. */
  wantedTools: boolean;
  stopped: boolean;
  /** The answer reached the limit of tokens. */
  cut: boolean;
  /** Kryn cut it: the model repeated itself. */
  repeated: boolean;
  promptTokens: number | null;
  cachedTokens: number | null;
  completionTokens: number | null;
  totalMs: number;
}

/** A request cut into tasks by an agent, done by others once approved. */
export interface ScheduleInput {
  /** `null`: a new one. */
  id: number | null;
  projectId: number;
  name: string;
  prompt: string;
  /** `null`: the general assistant. */
  agentId: number | null;
  providerId: number;
  model: string;
  /** Bit 0 Sunday … bit 6 Saturday; 0: once, on `date`. */
  days: number;
  /** Local, `HH:MM`. */
  time: string;
  /** Local, `YYYY-MM-DD`. */
  date: string | null;
}

export interface ScheduleRun {
  session: Session;
  /** What its answers used, those of the agents it asked too. */
  uses: SideUse[];
}

export interface Schedule extends ScheduleInput {
  id: number;
  paused: boolean;
  /** `null`: none to come. */
  nextAt: string | null;
  /** The last one not done in time, until it is launched or left. */
  missedAt: string | null;
  lastError: string | null;
  /** The last ones first. */
  runs: ScheduleRun[];
}

/** A version of Kryn newer than this one. */
export interface NewVersion {
  version: string;
  /** Markdown, may be empty. */
  notes: string;
}

export interface UpdateProgress {
  received: number;
  total: number | null;
}

/** `kryn://schedule`: a scheduled task started, could not, or was missed. */
export interface ScheduleEvent {
  name: string;
  missed: boolean;
  error: string | null;
}

export interface Plan {
  id: number;
  projectId: number;
  title: string;
  request: string;
  status: "draft" | "approved" | "stopped" | "refused";
  autonomous: boolean;
  /** Session of the planner; `null` if it was deleted. */
  sessionId: number | null;
  /** The planner is answering. */
  planning: boolean;
  createdAt: string;
  tasks: PlanTask[];
}

/** One request given to several models, each in its own copy of the project. */
export interface Duel {
  id: number;
  projectId: number;
  title: string;
  request: string;
  autonomous: boolean;
  /** Command run in each copy after the answer. */
  check: ProjectCheck["check"];
  /** Number of the contestant whose work was merged. */
  winner: number | null;
  createdAt: string;
  contestants: Contestant[];
}

/** A contestant of a duel where one was kept, as it was then. */
export interface DuelResult {
  /** The duel may be deleted. */
  duelId: number;
  providerId: number;
  providerName: string;
  model: string;
  kept: boolean;
  /** `null`: no check, or it did not go to its end. */
  passed: boolean | null;
  workedMs: number;
  /** What its answer to the request used. `null`: unknown. */
  uses: SideUse[] | null;
}

export interface Contestant extends ContestantInput {
  number: number;
  agentName: string | null;
  providerName: string;
  status: "waiting" | "running" | "checking" | "done" | "error" | "cancelled" | "interrupted";
  error: string | null;
  /** `null`: not started, or deleted. */
  sessionId: number | null;
  /** While it answers. */
  startedAt: string | null;
  /** What it worked before. */
  workedMs: number;
  /** Result of the command. */
  check: CheckRun | null;
  /** Why the command could not run. */
  checkError: string | null;
  uses: SideUse[];
}

export interface ContestantInput {
  /** `null`: the general assistant. */
  agentId: number | null;
  providerId: number;
  model: string;
}

export interface DuelInput {
  projectId: number;
  request: string;
  autonomous: boolean;
  check: ProjectCheck["check"];
  contestants: ContestantInput[];
}

export interface TaskInput {
  title: string;
  instructions: string;
  agentId: number;
  providerId: number;
  model: string;
  /** Numbers of the tasks it waits for: their place in the plan, from 1. */
  dependsOn: number[];
}

export interface PlanTask extends TaskInput {
  number: number;
  agentName: string;
  providerName: string;
  status: "waiting" | "running" | "done" | "error" | "cancelled" | "interrupted";
  error: string | null;
  sessionId: number | null;
  startedAt: string | null;
  endedAt: string | null;
  /** Its session waits for a decision of the user. */
  awaiting: boolean;
  /** Last answer of its session, once done. */
  answer: string | null;
}

export interface ProjectInstructions {
  path: string;
  exists: boolean;
  content: string | null;
  truncated: boolean;
}

/** A piece of a text, `found`: what was searched. */
export interface SearchPart {
  text: string;
  found: boolean;
}

export interface SearchExcerpt {
  /** For an agent asked by the session: the message that asked it. */
  messageId: number;
  role: "user" | "assistant";
  asked: boolean;
  at: string;
  parts: SearchPart[];
}

export interface FoundSession {
  sessionId: number;
  projectId: number | null;
  project: string | null;
  title: SearchPart[];
  archived: boolean;
  updatedAt: string;
  excerpts: SearchExcerpt[];
}

export interface SearchResults {
  sessions: FoundSession[];
  /** Without case or accents. */
  terms: string[];
  more: boolean;
}

/** The files of the folder where a session works, except those Git ignores and those that may hold secrets. */
export interface ProjectFiles {
  folder: string;
  /** From this folder, with `/`. */
  files: string[];
  /** There are more. */
  cut: boolean;
}

export interface ProjectFolder {
  /** Folders first. `ignored`: by Git, or an installed package. */
  entries: { name: string; folder: boolean; ignored: boolean; secret: boolean; link: boolean }[];
  /** There are more. */
  cut: boolean;
}

/**
 * `cut`: only the beginning. `utf8`: false if some characters could not be read. `version`: to
 * replace this text, `null` if it cannot be edited.
 */
export type ProjectFile =
  | { kind: "text"; text: string; size: number; cut: boolean; utf8: boolean; version: string | null }
  | { kind: "binary"; size: number }
  | { kind: "secret" };

export interface PickedAttachments {
  files: AttachmentMeta[];
  errors: string[];
  /** Documents that need a password. */
  locked: string[];
}

export interface TerminalSize {
  cols: number;
  rows: number;
}

/** PowerShell 7, the PowerShell of Windows, cmd, Git Bash. */
export type Shell = "pwsh" | "powershell" | "cmd" | "bash";

/** Output of a terminal, as bytes, then its end. */
export type TerminalMessage = ArrayBuffer | { exitCode: number };

export const ipc = {
  appStatus: () => invoke<AppStatus>("app_status"),
  settingsGet: <T = unknown>(key: string) => invoke<T | null>("settings_get", { key }),
  settingsSet: (key: string, value: unknown) => invoke<void>("settings_set", { key, value }),
  settingsDelete: (key: string) => invoke<boolean>("settings_delete", { key }),
  settingsList: (prefix: string) =>
    invoke<Record<string, unknown>>("settings_list", { prefix }),
  eventsRecent: (limit: number) => invoke<EventRecord[]>("events_recent", { limit }),
  systemLoad: () => invoke<Load>("system_load"),
  modelUsage: (hours: number | null) => invoke<ModelUse[]>("model_usage", { hours }),
  activityLog: (filter: LogFilter, limit: number) => invoke<LogEntry[]>("activity_log", { filter, limit }),
  projectsList: () => invoke<Project[]>("projects_list"),
  projectsPickFolder: (title = t("dialogs.addProject")) => invoke<string | null>("projects_pick_folder", { title }),
  projectsAdd: (path: string) => invoke<Project>("projects_add", { path }),
  projectsRemove: (id: number) => invoke<void>("projects_remove", { id }),
  projectsMarkOpened: (id: number) => invoke<Project>("projects_mark_opened", { id }),
  /** `session`: those of its copy of the project, if it has one. */
  runCommands: (project: number, session: number | null) => invoke<RunCommands>("run_commands", { project, session }),
  runCommandsSet: (project: number, commands: string[]) => invoke<string[]>("run_commands_set", { project, commands }),
  projectsSetSetup: (id: number, command: string | null) => invoke<Project>("projects_set_setup", { id, command }),
  projectsSetPreferred: (id: number, agent: number | null, model: Project["preferredModel"]) =>
    invoke<Project>("projects_set_preferred", { id, agent, model }),
  projectsSetLocalOnly: (id: number, on: boolean) => invoke<Project>("projects_set_local_only", { id, on }),
  projectsOpenFolder: (id: number) => invoke<void>("projects_open_folder", { id }),
  projectsGitStatus: (id: number) => invoke<GitStatus>("projects_git_status", { id }),
  gitChanges: (place: GitPlace) => invoke<GitChanges>("git_changes", { ...place }),
  /** `commit`: what this commit changed, instead of what changed since the last one. */
  /** `from`: compares `commit` with this one instead of its parent. */
  gitDiff: (place: GitPlace, file: GitChange, commit: string | null, from: string | null = null) =>
    invoke<GitDiff>("git_diff", {
      ...place,
      query: { path: file.path, oldPath: file.oldPath, untracked: file.kind === "untracked", commit, from },
    }),
  gitLog: (place: GitPlace, skip: number) => invoke<GitCommit[]>("git_log", { ...place, skip }),
  gitCommitDetail: (place: GitPlace, hash: string) =>
    invoke<GitCommitDetail>("git_commit_detail", { ...place, hash }),
  gitBranches: (place: GitPlace) => invoke<GitBranch[]>("git_branches", { ...place }),
  /** The whole content of these files, as it is on the disk. */
  gitCommit: (place: GitPlace, paths: string[], message: string, partial: GitPartial[] = []) =>
    invoke<{ head: string; files: number }>("git_commit", { ...place, paths, message, partial }),
  /** A file of a merge in conflict: the whole version of one side ("ours": the current branch). */
  gitConflictTake: (place: GitPlace, path: string, side: "ours" | "theirs") =>
    invoke<void>("git_conflict_take", { ...place, path, side }),
  /** Refused while the file still has conflict markers. */
  gitConflictResolved: (place: GitPlace, path: string) => invoke<void>("git_conflict_resolved", { ...place, path }),
  gitConflictFinish: (place: GitPlace) => invoke<{ head: string; files: number }>("git_conflict_finish", { ...place }),
  gitConflictAbort: (place: GitPlace) => invoke<void>("git_conflict_abort", { ...place }),
  /** Only in the folder of the project. Never forced. */
  gitPush: (project: number) => invoke<GitExchanged>("git_push", { project }),
  /** The files move forward; if the branch has commits of its own, `merge` (agreed by the user) merges. */
  gitPull: (project: number, merge = false) => invoke<GitExchanged>("git_pull", { project, merge }),
  /** Reads what the server has, without changing the files. */
  gitFetch: (project: number) => invoke<void>("git_fetch", { project }),
  /** "owner/name" of the remotes on GitHub, which is not asked anything. */
  githubRepositories: (project: number) => invoke<string[]>("github_repositories", { project }),
  githubPulls: (project: number, repo: string) => invoke<GithubListed<GithubPull>>("github_pulls", { project, repo }),
  githubPull: (project: number, repo: string, number: number) => invoke<GithubPullDetail>("github_pull", { project, repo, number }),
  githubPullDiff: (project: number, repo: string, number: number) =>
    invoke<GithubPullDiff[]>("github_pull_diff", { project, repo, number }),
  githubProposal: (project: number, repo: string) => invoke<GithubProposal>("github_proposal", { project, repo }),
  /** `existed`: nothing was created, one was already open for this branch. */
  githubPullCreate: (project: number, repo: string, pull: GithubNewPull) =>
    invoke<{ number: number; existed: boolean }>("github_pull_create", { project, repo, pull }),
  githubIssues: (project: number, repo: string) => invoke<GithubListed<GithubIssue>>("github_issues", { project, repo }),
  githubIssue: (project: number, repo: string, number: number) => invoke<GithubIssueDetail>("github_issue", { project, repo, number }),
  gitCreateBranch: (place: GitPlace, name: string) => invoke<void>("git_create_branch", { ...place, name }),
  gitWork: (project: number, session: number) => invoke<GitWork>("git_work", { project, session }),
  gitMergePreview: (project: number, sessions: number[]) => invoke<MergePreview>("git_merge_preview", { project, sessions }),
  gitMerge: (project: number, sessions: number[], { branch, head, work }: MergePreview, message: string) =>
    invoke<{ head: string; files: number }>("git_merge", { project, sessions, agreed: { branch, head, work }, message }),
  gitSwitchBranch: (place: GitPlace, name: string) => invoke<void>("git_switch_branch", { ...place, name }),
  /** Native save dialog; null if cancelled. */
  backupSave: () => invoke<{ path: string; size: number } | null>("backup_save", { title: t("dialogs.saveBackup") }),
  /** Native file picker; checks the backup, replaces nothing. Null if cancelled. */
  backupOpen: () => invoke<BackupInfo | null>("backup_open", { title: t("dialogs.restoreBackup") }),
  /** Restarts Kryn on the backup opened last. */
  backupRestore: () => invoke<void>("backup_restore"),
  backupAuto: () => invoke<AutoBackup>("backup_auto"),
  /** Turned on, one is made at once. */
  backupAutoTurn: (on: boolean) => invoke<AutoBackup>("backup_auto_turn", { on }),
  /** Native folder picker. Null if cancelled. One is made at once in the new folder. */
  backupAutoPick: () => invoke<AutoBackup | null>("backup_auto_folder", { title: t("dialogs.backupFolder") }),
  backupAutoUsualFolder: () => invoke<AutoBackup | null>("backup_auto_folder", { title: null }),
  vaultStatus: () => invoke<VaultStatus>("vault_status"),
  vaultMoveKey: (to: KeyPlace) => invoke<void>("vault_move_key", { to }),
  /** `false`: OpenAI did not confirm that this access is withdrawn. */
  vaultRemove: (reference: string) => invoke<boolean>("vault_remove", { reference }),
  vaultStartOver: () => invoke<void>("vault_start_over"),
  providersList: () => invoke<ProviderConfig[]>("providers_list"),
  providersUpsert: (input: ProviderInput) => invoke<ProviderConfig>("providers_upsert", { input }),
  providersDelete: (id: number) => invoke<void>("providers_delete", { id }),
  /** `null` removes the key. The key is never returned by the backend. */
  providersSetSecret: (id: number, value: string | null) =>
    invoke<ProviderConfig>("providers_set_secret", { id, value }),
  providersTest: (id: number) => invoke<Health>("providers_test", { id }),
  providersModels: (id: number) => invoke<ModelInfo[]>("providers_models", { id }),
  /** For each server: how many models that can chat it has, `null` if it does not answer. Nothing is saved. */
  antigravityQuota: () => invoke<AgyQuota[]>("antigravity_quota"),
  providersFind: (servers: [ProviderKind, string][]) => invoke<(number | null)[]>("providers_find", { servers }),
  runtimeStatus: (force: boolean) => invoke<ProviderRuntime[]>("runtime_status", { force }),
  sessionsList: (projectId: number | null) => invoke<Session[]>("sessions_list", { projectId }),
  agentsList: () => invoke<Agent[]>("agents_list"),
  agentsPresets: () => invoke<AgentSpec[]>("agents_presets"),
  agentsTools: () => invoke<ToolInfo[]>("agents_tools"),
  /** Tools of MCP servers given to the sessions without agent, created from now on. */
  agentsAssistantTools: () => invoke<string[]>("agents_assistant_tools"),
  agentsSetAssistantTools: (tools: string[]) => invoke<string[]>("agents_set_assistant_tools", { tools }),
  agentsSave: (id: number | null, spec: AgentSpec) => invoke<Agent>("agents_save", { id, spec }),
  agentsDelete: (id: number) => invoke<void>("agents_delete", { id }),
  routingList: () => invoke<Route[]>("routing_list"),
  routingSet: (role: AgentRole, model: Omit<Route, "role"> | null) =>
    invoke<Route[]>("routing_set", { role, providerId: model?.providerId ?? null, model: model?.model ?? null }),
  mcpList: () => invoke<McpServer[]>("mcp_list"),
  /** Starts it (again) if it is turned on. Returns its id. */
  mcpSave: (input: McpInput) => invoke<number>("mcp_save", { input }),
  mcpRestart: (id: number) => invoke<void>("mcp_restart", { id }),
  mcpDelete: (id: number) => invoke<void>("mcp_delete", { id }),
  chatgptAccount: (id: number) => invoke<ChatgptAccount>("chatgpt_account", { id }),
  /** As `mcpSignIn`. Then the provider is turned on. */
  chatgptSignIn: (id: number, page: string) => invoke<ChatgptAccount>("chatgpt_sign_in", { id, page }),
  chatgptSignInStop: () => invoke<void>("chatgpt_sign_in_stop"),
  /** Forgotten here in any case; returns whether OpenAI confirmed it. */
  chatgptSignOut: (id: number) => invoke<boolean>("chatgpt_sign_out", { id }),
  /** Opens the browser; resolves once the user signed in. `page`: what the browser then shows. */
  mcpSignIn: (id: number, page: string) => invoke<void>("mcp_sign_in", { id, page }),
  mcpOffers: () => invoke<McpOffer[]>("mcp_offers"),
  mcpPrompt: (server: string, name: string, args: Record<string, string>) => invoke<string>("mcp_prompt", { server, name, args }),
  /** Read now, and again when the message is sent. */
  mcpResource: (server: string, uri: string) => invoke<AttachmentMeta>("mcp_resource", { server, uri }),
  mcpSignOut: (id: number) => invoke<void>("mcp_sign_out", { id }),
  sessionsCreate: (projectId: number | null, providerId: number, model: string, agentId: number | null, ownCopy: boolean) =>
    invoke<Session>("sessions_create", { projectId, providerId, model, agentId, ownCopy }),
  sessionsMessages: (id: number) => invoke<Message[]>("sessions_messages", { id }),
  sessionsRestartPreview: (id: number, messageId: number) => invoke<LeftBehind>("sessions_restart_preview", { id, messageId }),
  /** Hides this message and the following ones; returns it, to be written again. `undo`: puts back the files first. */
  sessionsRestart: (id: number, messageId: number, undo: boolean) => invoke<Message>("sessions_restart", { id, messageId, undo }),
  /** Every project. A new search ends the one before, which then finds nothing. */
  sessionsSearch: (query: string) => invoke<SearchResults>("sessions_search", { query }),
  sessionsActive: () => invoke<Session[]>("sessions_active"),
  /** The asked agents at work, all projects. */
  sessionsActiveAsked: () => invoke<Session[]>("sessions_active_asked"),
  /** Native save dialog; resolves to the written path, or null if cancelled. */
  sessionsExport: (id: number, format: ExportFormat) =>
    invoke<string | null>("sessions_export", { id, format, title: t("dialogs.exportSession") }),
  modelParamsGet: (providerId: number, model: string) => invoke<ModelParams>("model_params_get", { providerId, model }),
  modelParamsSet: (providerId: number, model: string, params: ModelParams) =>
    invoke<ModelParams>("model_params_set", { providerId, model, params }),
  sessionsRename: (id: number, title: string) => invoke<Session>("sessions_rename", { id, title }),
  sessionsSetPinned: (id: number, pinned: boolean) => invoke<Session>("sessions_set_pinned", { id, pinned }),
  sessionsSetArchived: (id: number, archived: boolean) => invoke<Session>("sessions_set_archived", { id, archived }),
  /** `null`: awake now. */
  sessionsSetSnoozed: (id: number, until: string | null) => invoke<Session>("sessions_set_snoozed", { id, until }),
  /** Wakes the sessions whose time has come, all projects. */
  sessionsWakeDue: () => invoke<Session[]>("sessions_wake_due"),
  sessionsSetModel: (id: number, providerId: number, model: string) =>
    invoke<Session>("sessions_set_model", { id, providerId, model }),
  sessionsDelete: (id: number, loseChanges: boolean) => invoke<void>("sessions_delete", { id, loseChanges }),
  sessionsWorktree: (id: number) => invoke<WorktreeState | null>("sessions_worktree", { id }),
  /** Copies in `.kryn-wt` that no session uses. */
  worktreesLeftover: () => invoke<Leftover[]>("worktrees_leftover"),
  worktreesRemoveLeftover: (projectId: number, top: string, loseChanges: boolean) =>
    invoke<void>("worktrees_remove_leftover", { projectId, top, loseChanges }),
  sessionsOpenFolder: (id: number) => invoke<void>("sessions_open_folder", { id }),
  foldersList: (project: number) => invoke<ProjectFolder[]>("folders_list", { project }),
  foldersAdd: (project: number, path: string) => invoke<ProjectFolder>("folders_add", { project, path }),
  foldersSetWrite: (id: number, on: boolean) => invoke<void>("folders_set_write", { id, on }),
  foldersRemove: (id: number) => invoke<void>("folders_remove", { id }),
  allowedCommandsList: (project: number) => invoke<AllowedCommand[]>("allowed_commands_list", { project }),
  allowedCommandsRemove: (id: number) => invoke<void>("allowed_commands_remove", { id }),
  /** Message templates of the project, `.kryn/commands/<name>.md`. */
  promptsList: (project: number) => invoke<Templates>("prompts_list", { project }),
  projectFileGet: (project: number) => invoke<ProjectFileStatus>("project_file_get", { project }),
  /** `content`: the text shown to the user; refused if the file has changed since. */
  projectFileApprove: (project: number, content: string) => invoke<void>("project_file_approve", { project, content }),
  projectFileRevoke: (project: number) => invoke<void>("project_file_revoke", { project }),
  /** `project`: `null` for the skills of the user only. */
  skillsList: (project: number | null) => invoke<Skills>("skills_list", { project }),
  skillsShow: (project: number | null, folder: string) => invoke<SkillText>("skills_show", { project, folder }),
  skillsEnable: (folder: string, on: boolean) => invoke<void>("skills_enable", { folder, on }),
  /** `fingerprint`: that of the files shown; refused if they have changed since. */
  skillsApprove: (project: number, folder: string, fingerprint: string) => invoke<void>("skills_approve", { project, folder, fingerprint }),
  skillsRevoke: (project: number, folder: string) => invoke<void>("skills_revoke", { project, folder }),
  skillsOpenFolder: (project: number | null, folder: string) => invoke<void>("skills_open_folder", { project, folder }),
  /** `null`: stopped. */
  sessionsCompact: (id: number, instruction: string) => invoke<Summary | null>("sessions_compact", { id, instruction }),
  /** The oldest first. */
  sessionsSummaries: (id: number) => invoke<Summary[]>("sessions_summaries", { id }),
  sessionsSummaryRemove: (id: number) => invoke<void>("sessions_summary_remove", { id }),
  sessionsCancel: (id: number) => invoke<void>("sessions_cancel", { id }),
  /** A message written while the session works. False: the turn is ending, send it afterwards. */
  sessionsTell: (id: number, text: string) => invoke<boolean>("sessions_tell", { id, text }),
  /** Returns once the turn has started; the answer arrives as `kryn://session` events. */
  sessionsSend: (id: number, text: string, attachments: string[], agentId: number | null) =>
    invoke<void>("sessions_send", { id, text, attachments, agentId }),
  /** What is written in the message boxes and not sent, all sessions. */
  unsentList: () => invoke<{ sessionId: number; text: string; attachments: AttachmentMeta[] }[]>("unsent_list"),
  /** An empty box is forgotten. */
  unsentKeep: (session: number, text: string, attachments: AttachmentMeta[]) => invoke<void>("unsent_keep", { session, text, attachments }),
  filesList: (place: GitPlace) => invoke<ProjectFiles>("files_list", { ...place }),
  /** `path`: from the root, "." for the root. */
  filesFolder: (place: GitPlace, path: string) => invoke<ProjectFolder>("files_folder", { ...place, path }),
  /** `reveal`: even if the file may hold secrets. */
  filesRead: (place: GitPlace, path: string, reveal: boolean) => invoke<ProjectFile>("files_read", { ...place, path, reveal }),
  /** Returns the new version. Refused if the file is no longer that of `version`; `null`: if there is one. */
  filesWrite: (place: GitPlace, path: string, text: string, version: string | null) =>
    invoke<string>("files_write", { ...place, path, text, version }),
  /** Creates it empty, with the folders that lead to it. Returns its path. */
  filesCreate: (place: GitPlace, path: string, folder: boolean) => invoke<string>("files_create", { ...place, path, folder }),
  /** Nothing is replaced. Returns the new path. */
  filesRename: (place: GitPlace, from: string, to: string) => invoke<string>("files_rename", { ...place, from, to }),
  /** To the Recycle Bin. False if the user said no when Windows asked whether to lose it for good. */
  filesDelete: (place: GitPlace, path: string) => invoke<boolean>("files_delete", { ...place, path }),
  /** In the Explorer, selected in the folder that holds it. */
  filesReveal: (place: GitPlace, path: string) => invoke<void>("files_reveal", { ...place, path }),
  /** The window then asks before it closes (`kryn://unsaved`), and Kryn does not restart by itself. */
  filesUnsaved: (unsaved: boolean) => invoke<void>("files_unsaved", { unsaved }),
  /** Closes Kryn without asking. */
  filesQuit: () => invoke<void>("files_quit"),
  sessionsSetPermissionLevel: (id: number, level: PermissionLevel) =>
    invoke<Session>("sessions_set_permission_level", { id, level }),
  /** Gives a session without agent the tools chosen for the assistant now. */
  sessionsUpdateTools: (id: number) => invoke<Session>("sessions_update_tools", { id }),
  /** The oldest first. */
  sessionsToolUpdates: (id: number) => invoke<ToolUpdate[]>("sessions_tool_updates", { id }),
  /** Only for a conversation without a project, and for good. */
  sessionsGiveProject: (id: number, projectId: number) => invoke<Session>("sessions_give_project", { id, projectId }),
  toolCallsAnswer: (id: number, answer: ToolAnswer, note: string | null = null) =>
    invoke<void>("tool_calls_answer", { id, answer, note }),
  toolCallsDiff: (id: number) => invoke<FileDiff>("tool_calls_diff", { id }),
  /** Of a call of Antigravity, which may change several files. `blind`: written whole, over a content that is not known. */
  toolCallsChanges: (id: number) => invoke<(FileDiff & { blind: boolean })[]>("tool_calls_changes", { id }),
  /** Returns the message of the call. */
  toolCallsUndo: (id: number) => invoke<Message>("tool_calls_undo", { id }),
  sessionsTools: (id: number) => invoke<(ToolInfo | ExternalToolInfo)[]>("sessions_tools", { id }),
  attachmentsPick: (startDir: string | null) => invoke<PickedAttachments>("attachments_pick", { startDir, title: t("dialogs.attachFiles") }),
  attachmentsDropped: (paths: string[]) => invoke<PickedAttachments>("attachments_dropped", { paths }),
  attachmentsUnlock: (path: string, password: string) => invoke<AttachmentMeta>("attachments_unlock", { path, password }),
  /** Files copied in the Explorer; nothing if the clipboard holds something else. */
  attachmentsClipboard: () => invoke<PickedAttachments>("attachments_clipboard"),
  /** An image that is not a file, in base64. */
  attachmentsImage: (data: string) => invoke<AttachmentMeta>("attachments_image", { data }),
  plansList: (projectId: number) => invoke<Plan[]>("plans_list", { projectId }),
  /** Approved plans not finished, all projects. */
  plansUnderWay: () => invoke<Plan[]>("plans_under_way"),
  /** The tasks arrive when the agent answers (`kryn://plan` and session events). */
  plansCreate: (projectId: number, agentId: number, providerId: number, model: string, request: string) =>
    invoke<Plan>("plans_create", { projectId, agentId, providerId, model, request }),
  plansSave: (id: number, title: string, tasks: TaskInput[]) => invoke<Plan>("plans_save", { id, title, tasks }),
  plansApprove: (id: number, autonomous: boolean) => invoke<void>("plans_approve", { id, autonomous }),
  plansRefuse: (id: number) => invoke<void>("plans_refuse", { id }),
  plansStop: (id: number) => invoke<void>("plans_stop", { id }),
  plansResume: (id: number) => invoke<void>("plans_resume", { id }),
  plansRetry: (id: number, number: number) => invoke<void>("plans_retry", { id, number }),
  plansMarkDone: (id: number, number: number) => invoke<void>("plans_mark_done", { id, number }),
  /** Whether this build knows the key its updates are signed with. */
  updateSupported: () => invoke<boolean>("update_supported"),
  /** `null`: this version is the last one. */
  updateCheck: () => invoke<NewVersion | null>("update_check"),
  /** Kryn closes and opens again: only ends on an error. */
  updateInstall: (onProgress: (p: UpdateProgress) => void) => {
    const channel = new Channel<UpdateProgress>();
    channel.onmessage = onProgress;
    return invoke<void>("update_install", { channel });
  },
  schedulesList: () => invoke<Schedule[]>("schedules_list"),
  schedulesSave: (input: ScheduleInput) => invoke<Schedule>("schedules_save", { input }),
  schedulesSetPaused: (id: number, paused: boolean) => invoke<void>("schedules_set_paused", { id, paused }),
  /** Now. Gives the session. */
  schedulesRun: (id: number) => invoke<number>("schedules_run", { id }),
  schedulesDismiss: (id: number) => invoke<void>("schedules_dismiss", { id }),
  schedulesDelete: (id: number) => invoke<void>("schedules_delete", { id }),
  plansDelete: (id: number) => invoke<void>("plans_delete", { id }),
  duelsList: (projectId: number) => invoke<Duel[]>("duels_list", { projectId }),
  /** Starts it too: what follows arrives through `kryn://duel`. */
  duelsCreate: (input: DuelInput) => invoke<number>("duels_create", { input }),
  duelsStop: (id: number) => invoke<void>("duels_stop", { id }),
  duelsRetry: (id: number, number: number) => invoke<void>("duels_retry", { id, number }),
  duelsCheck: (id: number, number: number) => invoke<void>("duels_check", { id, number }),
  /** Notes the contestant of this session as kept, without merging anything. */
  duelsKeep: (session: number) => invoke<void>("duels_keep", { session }),
  /** Notes the contestant whose work was merged without Kryn, if there is one. */
  duelsFindMerged: (id: number) => invoke<void>("duels_find_merged", { id }),
  duelsResults: (projectId: number) => invoke<DuelResult[]>("duels_results", { projectId }),
  /** `forget`: its result leaves the ranking too. */
  duelsDelete: (id: number, forget: boolean) => invoke<void>("duels_delete", { id, forget }),

  /** What the agent of this session did last in the page; `null`: nothing. */
  pageTestsDraft: (session: number) => invoke<PageTestDraft | null>("page_tests_draft", { session }),
  pageTestsList: (project: number) => invoke<PageTest[]>("page_tests_list", { project }),
  pageTestsSave: (session: number, test: NewPageTest) => invoke<PageTest>("page_tests_save", { session, test }),
  pageTestsSetFresh: (id: number, fresh: boolean) => invoke<PageTest>("page_tests_set_fresh", { id, fresh }),
  pageTestsRemove: (id: number) => invoke<void>("page_tests_remove", { id }),
  /** In the page of the preview, which must be open. `onStep`: the number of the step that begins. */
  pageTestsRun: (id: number, onStep: (step: number) => void) => invoke<PageReplay>("page_tests_run", { id, channel: new Channel(onStep) }),
  pageTestsStop: () => invoke<void>("page_tests_stop"),

  checksGet: (project: number) => invoke<ProjectCheck>("checks_get", { project }),
  /** `null` removes the command. */
  checksSet: (project: number, check: { command: string; timeoutS: number } | null) =>
    invoke<ProjectCheck["check"]>("checks_set", { project, check }),
  /** Runs the command of the project in the folder of the session; `onOutput` gets the output so far. */
  checksRun: (session: number, onOutput: (output: string) => void) =>
    invoke<CheckRun>("checks_run", { session, channel: new Channel(onOutput) }),
  checksStop: (session: number) => invoke<void>("checks_stop", { session }),
  /** `now`: checks at once; otherwise waits for the end of the next answer. */
  loopsStart: (session: number, maxFixes: number, now: boolean, chosen: LoopChoice, relay: RelayStep[], texts: LoopTexts) =>
    invoke<void>("loops_start", { session, maxFixes, now, chosen, relay, texts }),
  loopsStop: (session: number) => invoke<void>("loops_stop", { session }),
  loopsList: () => invoke<CheckLoop[]>("loops_list"),
  loopsDismiss: (session: number) => invoke<void>("loops_dismiss", { session }),
  /** A question answered with the conversation of the session, which keeps no trace of it. `earlier`: those before it. */
  sideAsk: (session: number, question: string, earlier: SideExchange[], onEvent: (ev: SideEvent) => void) =>
    invoke<SideAnswer>("side_ask", { session, question, earlier, channel: new Channel(onEvent) }),
  sideStop: (session: number) => invoke<void>("side_stop", { session }),
  sideUses: (session: number) => invoke<SideUse[]>("side_uses", { session }),

  projectInstructions: (projectId: number) =>
    invoke<ProjectInstructions>("project_instructions", { projectId }),
  /** Creates the file if it is missing. Returns its path from the folder of the project. */
  projectInstructionsCreate: (projectId: number) => invoke<string>("project_instructions_create", { projectId }),
  /** Opens a terminal in the folder of a project (`null`: folder of the user). */
  /** `sessionId`: opens it in the copy of this session. `shell`: `null` for PowerShell, 7 if installed. `command`: started instead of the shell. */
  terminalOpen: (
    projectId: number | null,
    sessionId: number | null,
    shell: Shell | null,
    command: string | null,
    size: TerminalSize,
    onMessage: (m: TerminalMessage) => void,
  ) =>
    invoke<{ id: number; windowsBuild: number }>("terminal_open", {
      projectId,
      sessionId,
      shell,
      command,
      size,
      channel: new Channel(onMessage),
    }),
  /** The installed ones. */
  terminalShells: () => invoke<Shell[]>("terminal_shells"),
  terminalWrite: (id: number, text: string) => invoke<void>("terminal_write", { id, text }),
  terminalResize: (id: number, size: TerminalSize) => invoke<void>("terminal_resize", { id, size }),
  /** This much output was displayed: the backend waits for it before sending more. */
  terminalSeen: (id: number, bytes: number) => invoke<void>("terminal_seen", { id, bytes }),
  terminalClose: (id: number) => invoke<void>("terminal_close", { id }),
  terminalCloseAll: () => invoke<void>("terminal_close_all"),
  previewOpen: (project: number, url: string, place: PreviewPlace) => invoke<void>("preview_open", { project, url, place }),
  /** `null`: hidden. */
  previewPlace: (place: PreviewPlace | null) => invoke<void>("preview_place", { place }),
  previewMove: (to: "back" | "forward" | "reload") => invoke<void>("preview_move", { to }),
  /** `null`: no page is open. */
  previewState: () => invoke<PreviewState | null>("preview_state"),
  previewClose: () => invoke<void>("preview_close"),
  previewPick: (on: boolean) => invoke<void>("preview_pick", { on }),
  /** Written by the page: see `readElement`. */
  previewPicked: () => invoke<unknown>("preview_picked"),
  previewErrors: () => invoke<PageErrors>("preview_errors"),
  /** What is seen of the page, as an image to attach. */
  previewCapture: () => invoke<AttachmentMeta>("preview_capture"),
  openExternal: (url: string) => invoke<void>("open_external", { url }),
  /** `dark`: `null` follows Windows. */
  notify: (title: string, body: string) => invoke<void>("notify", { title, body }),
  /** A title written by the small model; `null`: unchanged. */
  assistTitle: (id: number) => invoke<Session | null>("assist_title", { id }),
  assistCommitMessage: (place: GitPlace, paths: string[], partial: GitPartial[]) =>
    invoke<string>("assist_commit_message", { ...place, paths, partial }),
  windowSetTheme: (dark: boolean | null, background: string) => invoke<void>("window_set_theme", { dark, background }),
};
