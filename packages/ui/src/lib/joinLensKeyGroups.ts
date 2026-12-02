/** UI grouping only: preserve original row indices and values for JOIN / Mapping. */
export type JoinKeyGroup = {
  index: number;
  indices: number[];
  parts: unknown[];
};

/** Distinct complete JOIN tuples in the supplied *sample* (never full-set counts). */
export function groupJoinKeyRows(
  visibleIndices: readonly number[],
  keyForRow: (index: number) => readonly unknown[],
): JoinKeyGroup[] {
  const groups: JoinKeyGroup[] = [];
  const byKey = new Map<string, JoinKeyGroup>();
  for (const index of visibleIndices) {
    const parts = [...keyForRow(index)];
    // SQL NULL does not identify a join partner. Do not collapse multiple
    // incomplete source records into an apparently valid matching key.
    const valid = parts.length > 0 && parts.every(v => v !== null && v !== undefined);
    const identity = valid ? JSON.stringify(parts) : null;
    const existing = identity === null ? undefined : byKey.get(identity);
    if (existing) {
      existing.indices.push(index);
    } else {
      const item = { index, indices: [index], parts };
      groups.push(item);
      if (identity !== null) byKey.set(identity, item);
    }
  }
  return groups;
}
