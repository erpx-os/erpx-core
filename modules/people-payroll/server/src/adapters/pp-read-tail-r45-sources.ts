import 'server-only';
import contract from './pp-read-tail-r45-sources.json' with { type: 'json' };
/** Engagement and compensation-revision projection heads (G4 read-tail r45):
 * exact template bytes now live in the Rust-owned
 * `pp-read-tail-r45-sources.json` contract; this adapter carries no statement
 * token and keeps the export shapes unchanged. Pure read: no writes or locks. */

export const ppRd45EngagementProjection = (cols: string) =>
  contract.ppRd45EngagementProjection.split('{cols}').join(cols);

export const ppRd45CompRevisionProjection = (cols: string) =>
  contract.ppRd45CompRevisionProjection.split('{cols}').join(cols);
