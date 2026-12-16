import "server-only";
import { planIdentityStatement } from "./native-control-read-plan";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
/** Owner-local fixed projection for the POS Stripe holding-assignment role
 * read. The statement is planned by the native identity Control read-plan
 * registry (`pc_pos_holding_assignment_role` in control_read_plan.rs, the
 * byte-identical successor of the retired r28 role head) and
 * executed on the caller's own unit. Absent ids/company stay nullable binds,
 * so a missing fact matches no row instead of minting a role. */
const HOLDING_ASSIGNMENT_ROLE_KIND = 'pc_pos_holding_assignment_role';
type HoldingAssignmentRoleFacts = {assignmentId:string | undefined;userId:string | undefined;company_id:string | number | boolean | null;fact3:number;fact4:number;};
function readHoldingAssignmentRole(db:SqlDatabase,facts:HoldingAssignmentRoleFacts){
  return planIdentityStatement(db,HOLDING_ASSIGNMENT_ROLE_KIND,[facts.assignmentId ?? null,facts.userId ?? null,facts.company_id==null ? null : String(facts.company_id),facts.fact3,facts.fact4]).first();
}
export function posStripeIdentityAccessFacts(db:SqlDatabase){return {
readAssignments1:(facts:HoldingAssignmentRoleFacts)=>readHoldingAssignmentRole(db,facts),
readAssignments2:(facts:HoldingAssignmentRoleFacts)=>readHoldingAssignmentRole(db,facts)
};}
