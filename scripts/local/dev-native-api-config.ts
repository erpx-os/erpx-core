export const financeJournalListFields = [
  "financeJournalPosts",
  "financeJournalReversals",
  "financeJournalEdits",
  "financeFieldServiceInvoiceReads",
] as const;

export function financeJournalHoldingIds(reads: unknown): string[] {
  if (!Array.isArray(reads)) return [];
  const ids: string[] = [];
  for (const read of reads) {
    if (typeof read !== "object" || read === null) continue;
    const holdingId = (read as Record<string, unknown>).holdingId;
    if (typeof holdingId === "string" && holdingId && !ids.includes(holdingId))
      ids.push(holdingId);
  }
  return ids;
}

export function derivedWebBundleDir(
  fields: Record<string, unknown>,
  candidates: readonly string[],
): string | undefined {
  const configured = fields.webBundleDir;
  if (typeof configured === "string" && configured) return configured;
  return candidates.find((candidate) => candidate);
}

export function derivedFinanceJournalLists(
  fields: Record<string, unknown>,
): Record<string, string[]> {
  const ids = financeJournalHoldingIds(fields.financeJournalReads);
  if (!ids.length) return {};
  const companies = new Map<string, number>();
  for (const read of fields.financeJournalReads as { holdingId?: unknown }[])
    if (typeof read?.holdingId === "string")
      companies.set(read.holdingId, (companies.get(read.holdingId) ?? 0) + 1);
  const single = ids.filter((id) => companies.get(id) === 1);
  const derived: Record<string, string[]> = {};
  for (const field of financeJournalListFields) {
    if (fields[field] !== undefined) continue;
    derived[field] =
      field === "financeJournalPosts" || field === "financeFieldServiceInvoiceReads"
        ? [...ids]
        : [...single];
  }
  return Object.fromEntries(
    Object.entries(derived).filter(([, values]) => values.length > 0),
  );
}
