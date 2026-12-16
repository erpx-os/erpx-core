import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

/** The Rust Collaboration owner registry is the sole home of the read, guard
 * and lock SQL retired from the TypeScript adapters. Every kind is pinned
 * byte-for-byte by the owner's own plan test. */
const plan = readFileSync(
  resolve(__dirname, '../../../modules/collaboration/server/src/adapters/notification_statement.rs'),
  'utf8',
);

/** Exact SQL bytes the owner plans for a registered kind. */
export const planSql = (kind: string): string => {
  const found = new RegExp(`^\\s+"${kind}" => ("(?:[^"\\\\]|\\\\.)*"),$`, 'm').exec(plan);
  if (!found) throw new Error(`MISSING_PLAN_KIND:${kind}`);
  return JSON.parse(found[1]) as string;
};
