import 'server-only';
import contract from './pp-read-tail-round5-sources.json' with { type: 'json' };
/** By-id/second-predicate/status guard: exact template bytes now live in the
 * Rust-owned `pp-read-tail-round5-sources.json` contract; this adapter
 * substitutes only caller fragments and keeps the export shape. */

export const ppRdRound5ExistsByIdAndStatus = (
  table: string,
  column2: string,
  status: string,
) => contract.ppRdRound5ExistsByIdAndStatus
  .split('{table}').join(table)
  .split('{column2}').join(column2)
  .split('{status}').join(status);
