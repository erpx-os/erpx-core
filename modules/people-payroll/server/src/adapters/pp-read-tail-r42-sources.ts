import 'server-only';
import contract from './pp-read-tail-r42-sources.json' with { type: 'json' };
/** Four-column owner projection head (G4 read-tail r42): exact template bytes
 * now live in the Rust-owned `pp-read-tail-r42-sources.json` contract; this
 * adapter carries no statement token and keeps the export shape unchanged.
 * Pure read projection: no writes, locks or binds. */

export const ppRd42FourColOwnerProjection = (cols: string, table: string) =>
  contract.ppRd42FourColOwnerProjection
    .split('{cols}').join(cols)
    .split('{table}').join(table);
