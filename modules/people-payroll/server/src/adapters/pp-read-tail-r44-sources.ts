import 'server-only';
import contract from './pp-read-tail-r44-sources.json' with { type: 'json' };
/** Named source projection and purchase-clock probe heads (G4 read-tail r44):
 * exact template bytes now live in the Rust-owned
 * `pp-read-tail-r44-sources.json` contract; this adapter carries no statement
 * token and keeps the export shapes unchanged. Pure read: no writes or locks. */

export const ppRd44NamedSourceProjection = (cols: string, table: string, alias: string) =>
  contract.ppRd44NamedSourceProjection
    .split('{cols}').join(cols)
    .split('{table}').join(table)
    .split('{alias}').join(alias);

export const ppRd44PurchaseClockProbe = (predicate: string, clock: string, alias: string) =>
  contract.ppRd44PurchaseClockProbe
    .split('{predicate}').join(predicate)
    .split('{clock}').join(clock)
    .split('{alias}').join(alias);
