import 'server-only';
import contract from './pp-read-tail-round2b-sources.json' with { type: 'json' };
/** Not-exists guard head shared by the r62/r63 builders: exact template bytes
 * now live in the Rust-owned `pp-read-tail-round2b-sources.json` contract; this
 * adapter substitutes only caller fragments and keeps the export shape. */

export const ppRdRound2bNotExistsByOnePred = (
  table: string,
  column: string,
  tail: string,
) => contract.ppRdRound2bNotExistsByOnePred
  .split('{table}').join(table)
  .split('{column}').join(column)
  .split('{tail}').join(tail);
