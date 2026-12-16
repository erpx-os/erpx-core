/** Test-support mirror of the production iamJsonField parse (identity-access
 * adapters): parses a JSON column stored as text in a raw driver row. */
export const iamJsonField = (row: Record<string, unknown>, key: string): Record<string, unknown> =>
  typeof row[key] === "string" ? { ...row, [key]: JSON.parse(row[key] as string) } : row;

export const iamJsonFields = (row: Record<string, unknown>, ...keys: string[]): Record<string, unknown> =>
  keys.reduce<Record<string, unknown>>((acc, key) => iamJsonField(acc, key), row);
