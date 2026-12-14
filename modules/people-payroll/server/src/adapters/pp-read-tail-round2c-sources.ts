import 'server-only';
import contract from './pp-read-tail-round2c-sources.json' with { type: 'json' };
/** Star row-list head shared by the r57/r58/r59 builders: exact template bytes
 * now live in the Rust-owned `pp-read-tail-round2c-sources.json` contract; this
 * adapter substitutes only caller fragments and keeps the export shape. */

export const ppRdRound2cStarByOnePred = (
  table: string,
  column: string,
  tail: string,
) => contract.ppRdRound2cStarByOnePred
  .split('{table}').join(table)
  .split('{column}').join(column)
  .split('{tail}').join(tail);
