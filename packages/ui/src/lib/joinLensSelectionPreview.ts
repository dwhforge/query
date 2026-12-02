/** Visual inspection of selected Join Lens records. This is not a SQL JOIN result. */
export type LensPreviewColumn = { name: string; type: string };
export type LensPreviewSide = "left" | "right";
export type LensSelectionPreview = {
  kind: "pair" | "source";
  side: LensPreviewSide;
  columns: LensPreviewColumn[];
  rows: unknown[][];
  origins: LensPreviewSide[];
  highlightKeys: string[];
};

const label = (side: LensPreviewSide, name: string) =>
  `${side.toUpperCase()}.${name}`;

function prefixed(columns: readonly LensPreviewColumn[], side: LensPreviewSide): LensPreviewColumn[] {
  return columns.map(c => ({ name: label(side, c.name), type: c.type }));
}

function keys(side: LensPreviewSide, names: readonly string[]): string[] {
  return names.map(n => label(side, n));
}

/** Preserve original typed values and field order; never join by column name. */
export function pairPreview(
  leftColumns: readonly LensPreviewColumn[], leftRow: readonly unknown[], leftKeys: readonly string[],
  rightColumns: readonly LensPreviewColumn[], rightRow: readonly unknown[], rightKeys: readonly string[],
): LensSelectionPreview {
  return {
    kind: "pair",
    side: "left",
    columns: [...prefixed(leftColumns, "left"), ...prefixed(rightColumns, "right")],
    rows: [[...leftRow, ...rightRow]],
    origins: [...leftColumns.map(() => "left" as const), ...rightColumns.map(() => "right" as const)],
    highlightKeys: [...keys("left", leftKeys), ...keys("right", rightKeys)],
  };
}

/** A single unmatched selection is shown as its source row, not an empty JOIN. */
export function sourcePreview(
  side: LensPreviewSide, columns: readonly LensPreviewColumn[], row: readonly unknown[],
  keyNames: readonly string[],
): LensSelectionPreview {
  return {
    kind: "source",
    side,
    columns: prefixed(columns, side),
    rows: [[...row]],
    origins: columns.map(() => side),
    highlightKeys: keys(side, keyNames),
  };
}
