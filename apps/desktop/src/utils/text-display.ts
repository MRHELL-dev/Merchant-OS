/**
 * Formats a numeric count with an accurate singular or plural label
 * (e.g., 0 -> "0 entries", 1 -> "1 entry", 2 -> "2 entries").
 */
export function formatCountLabel(
  count: number,
  singular: string,
  plural: string = `${singular}s`
): string {
  const safeCount = typeof count === "number" && Number.isFinite(count) ? count : 0;
  return `${safeCount} ${safeCount === 1 ? singular : plural}`;
}
