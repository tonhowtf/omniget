// Adds the given ids to the current selection, keeping the ids already selected
// (for example, items picked in another curriculum tab).
export function addToSelection(selected: ReadonlySet<string>, ids: readonly string[]): Set<string> {
  const next = new Set(selected);
  for (const id of ids) next.add(id);
  return next;
}
