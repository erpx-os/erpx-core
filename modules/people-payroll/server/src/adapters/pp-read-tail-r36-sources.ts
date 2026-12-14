import 'server-only';
import contract from './pp-read-tail-r36-sources.json' with { type: 'json' };
/** Canonical parameterized read builders (G4 read-tail r36): exact template
 * bytes now live in the Rust-owned `pp-read-tail-r36-sources.json` contract;
 * this adapter substitutes only caller fragments, in argument order, and keeps
 * the export shapes unchanged. Pure read: no writes, locks or binds. */

export const ppRd36SinglePred = (cols: string, table: string, col: string) =>
  contract.ppRd36SinglePred
    .split('{cols}').join(cols)
    .split('{table}').join(table)
    .split('{col}').join(col);

export const ppRd36NumberedTwoPred = (cols: string, table: string, c1: string, c2: string) =>
  contract.ppRd36NumberedTwoPred
    .split('{cols}').join(cols)
    .split('{table}').join(table)
    .split('{c1}').join(c1)
    .split('{c2}').join(c2);
