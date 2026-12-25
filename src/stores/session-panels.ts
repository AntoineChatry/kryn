/** Sessions shown side by side at most. */
export const MAX_PANELS = 8;

/** Columns for this number of panels, on two rows at most beyond two. */
export const columns = (panels: number) => (panels <= 2 ? panels : Math.ceil(panels / 2));

/** Shows a session: next to the others, or in place of the selected one when there is no room. */
export function openPanel(panels: number[], id: number, selected: number | null): number[] {
  if (panels.includes(id)) return panels;
  if (panels.length < MAX_PANELS) return [...panels, id];
  const replaced = selected !== null && panels.includes(selected) ? selected : panels[panels.length - 1];
  return panels.map((x) => (x === replaced ? id : x));
}

/** Closes a panel. Returns the panels left and the one to select if it was this one. */
export function closePanel(panels: number[], id: number): { panels: number[]; next: number | null } {
  const at = panels.indexOf(id);
  const left = panels.filter((x) => x !== id);
  return { panels: left, next: left[Math.min(Math.max(at, 0), left.length - 1)] ?? null };
}
