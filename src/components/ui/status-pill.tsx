import { cn } from "@/lib/utils";

/** Status vocabulary and colours from DESIGN §5.0. Use only for real states. */
export type StatusTone = "ok" | "warn" | "paused" | "error" | "done" | "idle";

const TONES: Record<StatusTone, string> = {
  ok: "bg-ok/12 text-ok",
  warn: "bg-warn/12 text-warn",
  paused: "bg-paused/12 text-paused",
  error: "bg-destructive/12 text-destructive",
  done: "bg-info/12 text-info",
  idle: "bg-muted-foreground/12 text-muted-foreground",
};

export function StatusPill({
  tone,
  label,
  title,
  className,
}: {
  tone: StatusTone;
  label: string;
  title?: string;
  className?: string;
}) {
  return (
    <span
      title={title}
      className={cn(
        "inline-flex max-w-full items-center gap-1.5 rounded-full px-2 py-0.5 text-[0.6875rem] leading-4 font-medium",
        TONES[tone],
        className,
      )}
    >
      <span className="size-1.5 shrink-0 rounded-full bg-current" aria-hidden />
      <span className="truncate">{label}</span>
    </span>
  );
}
