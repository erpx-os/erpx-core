import {nativeBenefitGuard,nativeBenefitReadFirst,nativeBenefitWriteStatement} from "@erpx/benefits-server/adapters/native-benefit-read";
import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
const versionSteps:Record<string,string>={benefit_plan:"benefits_write_attachment_version_step_plan",benefit_dependent:"benefits_write_attachment_version_step_dependent",benefit_election:"benefits_write_attachment_version_step_election"};
const versionGuards:Record<string,string>={benefit_plan:"benefits_guard_attachment_plan_version",benefit_dependent:"benefits_guard_attachment_dependent_version",benefit_election:"benefits_guard_attachment_election_version"};
type SensitiveFact={company_id:string;version:number;status:string;branch_id:string|null;department_id:string|null;is_owner:number};

function sensitiveAttachmentTargetVersionGuard(
  db: SqlDatabase,
  commandId: string,
  targetType: string,
  targetId: string,
  companyId: string,
  version: number,
  index: number,
): SqlStatement | null {
  const kind = versionGuards[targetType];
  if (!kind) return null;
  return nativeBenefitGuard(
    db,
    kind,
    commandId,
    `sensitive-attachment-owner-${index}`,
    [targetId, companyId, version],
  );
}
function sensitiveAttachmentRecordVersionStep(
  db: SqlDatabase,
  targetType: string,
  targetId: string,
  expectedVersion: number,
  now = Date.now(),
): SqlStatement | null {
  const kind = versionSteps[targetType];
  if(!kind)return null;
  return nativeBenefitWriteStatement(db, kind, [now, targetId, expectedVersion]);
}
/** The dependent/election point reads are owned by the native Benefits read
 * plan registry; no TypeScript SQL remains for the pair. */
export function SensitiveAttachmentBenefitsFacts(db:SqlDatabase){return {
readBenefitDependents1:(facts:{userId:string;targetId:string;companyId:string;})=>nativeBenefitReadFirst<SensitiveFact>("benefits_rd_attachment_benefit_dependents",[facts.userId,facts.targetId,facts.companyId],db),
readBenefitElections1:(facts:{userId:string;targetId:string;companyId:string;})=>nativeBenefitReadFirst<SensitiveFact>("benefits_rd_attachment_benefit_elections",[facts.userId,facts.targetId,facts.companyId],db),versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>sensitiveAttachmentTargetVersionGuard(db,commandId,targetType,targetId,companyId,version,index),versionStep:(targetType:string,targetId:string,expectedVersion:number,now:number)=>sensitiveAttachmentRecordVersionStep(db,targetType,targetId,expectedVersion,now)
};}
