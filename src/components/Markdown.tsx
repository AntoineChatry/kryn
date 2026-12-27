import { Check, Copy } from "lucide-react";
import { memo, useEffect, useMemo, useState } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { Diagram, measureText } from "@/components/Diagram";
import { t } from "@/i18n";
import { highlight } from "@/lib/highlight";
import { ipc } from "@/lib/ipc";
import { draw } from "@/lib/mermaid";

// Model output is untrusted (DESIGN §4.3): raw HTML is not rendered (react-markdown
// ignores it without rehype-raw), images are not loaded (alt text only), links open in
// the system browser through a checked command instead of navigating the app.

interface HastNode {
  type: string;
  value?: string;
  tagName?: string;
  properties?: { className?: string[] };
  children?: HastNode[];
}

function textOf(n: HastNode): string {
  return n.value ?? (n.children ?? []).map(textOf).join("");
}

function CodeBlock({ code, lang, live }: { code: string; lang: string; live: boolean }) {
  const [html, setHtml] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [asCode, setAsCode] = useState(false);
  const mermaid = lang === "mermaid" && !live;
  const drawing = useMemo(() => (mermaid ? draw(code, measureText) : null), [code, mermaid]);

  useEffect(() => {
    // While the answer is streaming the block changes on every delta: highlight at the end.
    if (live || !lang) {
      setHtml(null);
      return;
    }
    let stale = false;
    highlight(code, lang).then(
      (h) => !stale && setHtml(h),
      () => !stale && setHtml(null),
    );
    return () => {
      stale = true;
    };
  }, [code, lang, live]);

  return (
    <div className="group/code relative my-2 overflow-hidden rounded-md border border-border bg-(--code)">
      <div className="flex items-center justify-between border-b border-border px-3 py-1 text-[0.6875rem] text-muted-foreground">
        <span className="font-mono">
          {lang || t("markdown.plainText")}
          {mermaid && !drawing && ` · ${t("markdown.notDrawn")}`}
        </span>
        {drawing && (
          <button type="button" className="mr-3 ml-auto hover:text-foreground" onClick={() => setAsCode(!asCode)}>
            {asCode ? t("markdown.seeDiagram") : t("markdown.seeCode")}
          </button>
        )}
        <button
          type="button"
          className="flex items-center gap-1 hover:text-foreground"
          onClick={() => {
            void navigator.clipboard.writeText(code).then(() => {
              setCopied(true);
              setTimeout(() => setCopied(false), 1500);
            });
          }}
        >
          {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
          {copied ? t("markdown.copied") : t("markdown.copy")}
        </button>
      </div>
      {drawing && !asCode ? (
        <Diagram drawing={drawing} label={t("markdown.diagram")} />
      ) : html ? (
        <div className="shiki-block overflow-x-auto px-3 py-2 font-mono text-xs select-text" dangerouslySetInnerHTML={{ __html: html }} />
      ) : (
        <pre className="overflow-x-auto px-3 py-2 font-mono text-xs select-text">
          <code>{code}</code>
        </pre>
      )}
    </div>
  );
}

function components(live: boolean): Components {
  return {
    pre({ node }) {
      const codeEl = (node as HastNode | undefined)?.children?.find((c) => c.tagName === "code");
      const cls = codeEl?.properties?.className?.find((c) => c.startsWith("language-"));
      const code = codeEl ? textOf(codeEl).replace(/\n$/, "") : "";
      return <CodeBlock code={code} lang={cls?.slice("language-".length) ?? ""} live={live} />;
    },
    code({ children }) {
      return <code className="rounded bg-accent px-1 py-0.5 font-mono text-[0.85em]">{children}</code>;
    },
    a({ href, children }) {
      return (
        <a
          href={href}
          title={href}
          className="text-primary underline underline-offset-2"
          onClick={(e) => {
            e.preventDefault();
            if (href) void ipc.openExternal(href).catch(() => undefined);
          }}
        >
          {children}
        </a>
      );
    },
    img({ alt, src }) {
      return <span className="text-muted-foreground" title={src}>{t("markdown.image", { name: alt || String(src ?? "") })}</span>;
    },
  };
}

const liveComponents = components(true);
const doneComponents = components(false);

export const Markdown = memo(function Markdown({ text, live = false }: { text: string; live?: boolean }) {
  return (
    <div className="markdown select-text">
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={live ? liveComponents : doneComponents}>
        {text}
      </ReactMarkdown>
    </div>
  );
});
