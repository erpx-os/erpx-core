import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {benefitAttachmentPeopleReadImage} from '@erpx/people-payroll-server/public/benefits-owner-facts';
import {benefitEligibilitySourceWitness} from '@erpx/learning-server/public/benefit-source-facts';
import {nativeBenefitReadFirst} from '@erpx/benefits-server/adapters/native-benefit-read';

const tables={benefit_plan:'benefit_plans',benefit_dependent:'benefit_dependents',benefit_election:'benefit_elections'} as const;
const images={benefit_plan:'benefits_rd_attachment_plan_image',benefit_dependent:'benefits_rd_attachment_dependent_image',benefit_election:'benefits_rd_attachment_election_image'} as const;
export function isBenefitAttachmentReadTarget(target:string):target is keyof typeof tables{return Object.hasOwn(tables,target);}

/** Full owner facts protect deferred and lazy reads without changing the
 * employee, document-manager or independent-review policy. */
export async function benefitAttachmentReadImage(database:SqlDatabase,actor:WorkContext,type:string,id:string){
 if(!isBenefitAttachmentReadTarget(type))return null;
 const row=await nativeBenefitReadFirst<{person_id:string|null;image:string}>(images[type],[id,actor.companyId],database);
 if(!row)return null;
 return JSON.stringify({record:row.image,people:await benefitAttachmentPeopleReadImage(database,actor.companyId,row.person_id,actor.userId),eligibility:type==='benefit_election'?await benefitEligibilitySourceWitness(database,actor.companyId,id):null});
}
