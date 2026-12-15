import { Fragment, type ReactNode } from "react";

/** A translated text whose `[[name]]` marks are replaced by elements. */
export function Rich({ text, parts }: { text: string; parts: Record<string, ReactNode> }) {
  return text.split(/\[\[(\w+)\]\]/).map((s, i) => <Fragment key={i}>{i % 2 ? parts[s] : s}</Fragment>);
}
