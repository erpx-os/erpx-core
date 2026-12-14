import 'server-only';
import contract from './pp-read-tail-round9-sources.json' with { type: 'json' };
/** Quoted projection fragment renderer for JOIN and FROM forms: exact template
 * bytes now live in the Rust-owned `pp-read-tail-round9-sources.json` contract;
 * this adapter substitutes only caller fragments and keeps the export shape. */

export const ppRdRound9ProjectionFragment = (
  keyword: 'JOIN' | 'FROM',
  columns: string,
  table: string,
  alias: string,
) => contract.ppRdRound9ProjectionFragment
  .split('{keyword}').join(keyword)
  .split('{columns}').join(columns)
  .split('{table}').join(table)
  .split('{alias}').join(alias);
