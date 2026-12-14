import { pmsRecordPropertyJoinSql } from "../pms-read-tail-r45-sql";
import contract from "../read-tail-fragments.json" with { type: "json" };
/** A single source identity for PMS records, bank reviews and charge corrections. */
export const pmsSourcesSql = `${pmsRecordPropertyJoinSql('sourceIdentity')}${contract.pmsSourcesTransferArm}${contract.pmsSourcesCorrectionArm}`;
