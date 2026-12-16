import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {Row} from '@erpx/people-payroll-server/public/people-evaluation-contract';
import {nativeLearningLock} from './native-learning-plan';
import {learningBuiltScheduledSegment,planLearningKind} from './native-learning-plan';
import {executeNativeAll,executeNativeFirst} from '@erpx/platform-runtime-server/public/native-plan';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
const evaluationLearningReadScope=async(database:SqlDatabase,actor:WorkContext)=>(await import('@erpx/learning-server/public/evaluation-source-policy')).evaluationLearningReadScope(database,actor);
export function peopleEvaluationLearningSourceLocks(database:SqlDatabase){return [nativeLearningLock('learning_lock_people_evaluation_sources',[],database)];}
/** Census-picked native dispatch, 18 kinds total (9 per site, <=24 budget
 * for this slice's 8 new scheduled kinds). Census over disabled/shadow plus
 * enforced permitted/denied actors (learning-module and records.read combos,
 * null and set branch/department scopes) rendered 5 distinct fixed
 * statements per site: the open sentinel, the two non-production enforced
 * variants (scheduled segment TRUE outside production), and the two
 * production FALSE variants (no engineering context, learning outside the
 * pilot release scope). The remaining production renders carry the
 * scheduled segment in exactly three forms, all covered by the shared
 * scheduled templates (one marker slot per site x permitted/denied,
 * census-verified): the built rollout segment constructed by the planner
 * from the compiled artifact (fails closed while unbuilt), and the
 * engineering-attestation segments (db-list and roster-3 identities)
 * passed as the trailing scheduled value and reconstructed identity-exact
 * by the Rust scheduled planner before splicing. A kind is selected only when the
 * scope rendered by the unchanged policy call matches structurally: the
 * TRUE sentinel with 0 args, or exactly 10 args with the scheduled segment
 * recomputed through the same public predicate the policy uses equalling
 * its fixed TRUE/FALSE render, the planner-built rollout segment, or an
 * engineering wrapper segment, for the leading TRUE/FALSE token. Any
 * other render plans kind '' and fails closed at the Rust plan route. Binds, order
 * and the shadow-mode purchase observation inside the unchanged scope call
 * are preserved exactly. */
const pickKind=(scope:import('@erpx/learning-server/public/evaluation-source-policy').EvaluationLearningReadScope,kinds:{open:string;permitted:string;denied:string;permittedProd:string;deniedProd:string;permittedEng:string;deniedEng:string;permittedBuilt:string;deniedBuilt:string}):{kind:string;scheduled?:string}=>{
 if(scope.open)return scope.args.length===0?{kind:kinds.open}:{kind:''};
 if(scope.args.length!==10)return {kind:''};
 const permitted=scope.permitted;
 const scheduled=scheduledFeaturePredicate('a.company_id','learning');
 if(scheduled==='TRUE')return {kind:permitted?kinds.permitted:kinds.denied};
 if(scheduled==='FALSE')return {kind:permitted?kinds.permittedProd:kinds.deniedProd};
 const built=learningBuiltScheduledSegment();
 if(built&&scheduled===built)return {kind:permitted?kinds.permittedBuilt:kinds.deniedBuilt};
 if(scheduled.includes('engineering_verification_contexts engineering WHERE')&&scheduled.includes('engineering_subject)'))return {kind:permitted?kinds.permittedEng:kinds.deniedEng,scheduled};
 return {kind:''};
};
const imageKinds={open:'learning_rd_people_evaluation_image_open',permitted:'learning_rd_people_evaluation_image_enforced_permitted',denied:'learning_rd_people_evaluation_image_enforced_denied',permittedProd:'learning_rd_people_evaluation_image_enforced_prod_permitted',deniedProd:'learning_rd_people_evaluation_image_enforced_prod_denied',permittedEng:'learning_rd_people_evaluation_image_scheduled_eng_permitted',deniedEng:'learning_rd_people_evaluation_image_scheduled_eng_denied',permittedBuilt:'learning_rd_people_evaluation_image_scheduled_built_permitted',deniedBuilt:'learning_rd_people_evaluation_image_scheduled_built_denied'};
const rowKinds={open:'learning_rd_people_evaluation_rows_open',permitted:'learning_rd_people_evaluation_rows_enforced_permitted',denied:'learning_rd_people_evaluation_rows_enforced_denied',permittedProd:'learning_rd_people_evaluation_rows_enforced_prod_permitted',deniedProd:'learning_rd_people_evaluation_rows_enforced_prod_denied',permittedEng:'learning_rd_people_evaluation_rows_scheduled_eng_permitted',deniedEng:'learning_rd_people_evaluation_rows_scheduled_eng_denied',permittedBuilt:'learning_rd_people_evaluation_rows_scheduled_built_permitted',deniedBuilt:'learning_rd_people_evaluation_rows_scheduled_built_denied'};
export async function peopleEvaluationLearningSourceImage(database:SqlDatabase,actor:WorkContext){const scope=await evaluationLearningReadScope(database,actor),{kind,scheduled}=pickKind(scope,imageKinds);return (await executeNativeFirst<{image:string}>(database,await planLearningKind(kind,[...scope.args,actor.companyId,actor.companyId,...(scheduled?[scheduled]:[])] as (string|number|null)[])))?.image??null;}
export function peopleEvaluationLearningFacts(database:SqlDatabase){return {
 async readEvaluationEvidenceSourcesTasksprojectslearning3(companyId:string,userId:string|null,sourceId:string|null,sourceId2:string|null,branchId:string|null,branchId2:string|null,departmentId:string|null,departmentId2:string|null,actor:WorkContext){const scope=await evaluationLearningReadScope(database,actor),{kind,scheduled}=pickKind(scope,rowKinds);return executeNativeAll<Row>(database,await planLearningKind(kind,[companyId,userId,sourceId,sourceId2,branchId,branchId2,departmentId,departmentId2,...scope.args,...(scheduled?[scheduled]:[])] as (string|number|null)[]));}
};}
