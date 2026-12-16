import 'server-only';
import contract from './pp-read-tail-round2d-sources.json' with { type: 'json' };
/** Exists-by-id guard shared by the r57/r64 builders: exact template bytes now
 * live in the Rust-owned `pp-read-tail-round2d-sources.json` contract; this
 * adapter substitutes only caller fragments and keeps the export shape. */

export const ppRdRound2dExistsById = (
  table: string,
  tail: string,
) => contract.ppRdRound2dExistsById
  .split('{table}').join(table)
  .split('{tail}').join(tail);
