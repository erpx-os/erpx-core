import 'server-only';
import contract from './pp-read-tail-round4-sources.json' with { type: 'json' };
/** By-id/by-company row probe: exact template bytes now live in the Rust-owned
 * `pp-read-tail-round4-sources.json` contract; this adapter substitutes only
 * caller fragments and keeps the export shape. Both binds stay at the caller. */

export const ppRdRound4ByProjectionIdCompany = (
  projection: string,
  table: string,
) => contract.ppRdRound4ByProjectionIdCompany
  .split('{projection}').join(projection)
  .split('{table}').join(table);
