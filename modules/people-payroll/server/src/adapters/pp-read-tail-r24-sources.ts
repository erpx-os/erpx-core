import 'server-only';
import contract from './pp-read-tail-r24-sources.json' with { type: 'json' };
/** Canonical target-id fragment (G4 read-tail r24): exact bytes now live in the
 * Rust-owned `pp-read-tail-r24-sources.json` contract (`pp_rd24_target_id`);
 * this adapter carries no statement token and keeps the export shape unchanged. */
export const PP_RD24_TARGET_ID_SQL = contract.ppRd24TargetId;
