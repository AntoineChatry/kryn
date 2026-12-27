import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

/** Bordered panel with an icon + title header (DESIGN §5.0). */
export function SectionCard({
  icon: Icon,
  title,
  actions,
  children,
  className,
}: {
  icon: LucideIcon;
  title: string;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={cn("rounded-lg border border-border bg-card/40", className)}>
      <header className="flex h-10 items-center gap-2 px-3">
        <Icon className="size-4 text-muted-foreground" strokeWidth={1.75} />
        <h2 className="text-[0.8125rem] font-medium">{title}</h2>
        {actions && <div className="ml-auto flex items-center gap-2">{actions}</div>}
      </header>
      <div className="border-t border-border">{children}</div>
    </section>
  );
}
