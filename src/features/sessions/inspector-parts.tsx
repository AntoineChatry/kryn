import { t } from "@/i18n";

export function Row({ label, children, title }: { label: string; children: React.ReactNode; title?: string }) {
  return (
    <>
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="min-w-0 break-words select-text" title={title}>
        {children}
      </dd>
    </>
  );
}

export const NA = (why: string) => (
  <span className="text-muted-foreground" title={why}>
    {t("inspector.na")}
  </span>
);

export function Section({ title, children, actions }: { title: string; children: React.ReactNode; actions?: React.ReactNode }) {
  return (
    <section className="border-b border-border px-3 py-3">
      <div className="mb-2 flex items-center gap-2">
        <h3 className="text-[0.6875rem] font-medium tracking-wide text-muted-foreground uppercase">{title}</h3>
        {actions && <div className="ml-auto flex gap-1">{actions}</div>}
      </div>
      {children}
    </section>
  );
}

export const Empty = ({ children }: { children: React.ReactNode }) => <p className="text-xs text-muted-foreground">{children}</p>;
