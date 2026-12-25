/** How far to scroll a view of this height so that the box can be seen: positions are from the top of the view. */
export function distance(top: number, bottom: number, height: number, block: "nearest" | "end"): number {
  if (block === "end") return bottom - height;
  if (top >= 0 && bottom <= height) return 0;
  if (top < 0 && bottom > height) return 0;
  // The shortest way: a box higher than the view stops at its first edge.
  return top < 0 === bottom - top <= height ? top : bottom - height;
}

/** Shows this element in its conversation, without moving the sessions side by side: a click would land on another one. */
export function showIn(element: HTMLElement | null, block: "nearest" | "end") {
  let view = element?.parentElement ?? null;
  while (view && !/auto|scroll/.test(getComputedStyle(view).overflowY)) view = view.parentElement;
  if (!element || !view) return;
  const box = element.getBoundingClientRect();
  const from = view.getBoundingClientRect().top + view.clientTop;
  view.scrollTop += distance(box.top - from, box.bottom - from, view.clientHeight, block);
}
