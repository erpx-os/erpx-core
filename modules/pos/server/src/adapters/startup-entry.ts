import 'server-only';
import {createHash} from 'node:crypto';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {loadIamAuthority} from '@erpx/identity-access-server/public/iam-store';
import {readPurchasedAccesses} from '@erpx/commercial-server/public/purchase-command-boundary';
import { nativePosStartupEntryAutoStatement } from "./native-pos-core-statement";
import { engineeringVerificationContext } from '@erpx/platform-administration-server/public/engineering-verification';
type PosStartupProductScope={companyId:string;branchId:string|null;departmentId:string|null;userId:string;assignmentId:string;assignmentVersion:number;role:string;sessionId:string;beta?:boolean};
const capabilities=['pos.sales','inventory.stock-core','finance.pos-posting'] as const;
/** Exact setup eligibility before any Work role selection. A real current
 * native Company Finance or Company/Branch Stock assignment is required; no
 * module discovery, role selection or new assignment is granted. */
export async function posStartupProductEntry(database:SqlDatabase,scope:PosStartupProductScope){
 if(scope.departmentId||!scope.sessionId||!Number.isSafeInteger(scope.assignmentVersion)||scope.assignmentVersion<1)return null;
 let iam:Awaited<ReturnType<typeof loadIamAuthority>>;try{iam=await loadIamAuthority(database,scope.companyId,scope.userId,scope.role,scope.sessionId);}catch(error){if(error instanceof ApiError&&(error.status===401||error.status===403))return null;throw error;}
 const access=await readPurchasedAccesses(database,'enforced',scope.companyId,capabilities);if(!capabilities.every(capability=>access[capability].history))return null;
 const permissionArgs:(string|number|null)[]=[];
 const permission=()=>{permissionArgs.push(scope.assignmentId,scope.userId,scope.role);};
 // Permission binds in the retired order (finance segment only when
 // non-branch, then the stock segment); the segments themselves are
 // planned in Rust.
 if(!scope.branchId){permission();permission();permission();}
 permission();permission();
 /** Every shape is planned in Rust from typed deployment facts: the
  * production flag and the engineering attestation facts (or null). The
  * Rust planner selects the dev/prod-unbuilt/prod-built/prod-eng segment,
  * stamps the release literal from the same compiled artifact, and
  * reconstructs + re-validates the attestation predicate identity-exact;
  * no scheduled/engineering SQL fragment is built here. A fail-closed
  * planner rejection maps to the same unavailable surface the retired
  * TypeScript gate threw. */
 const eng=engineeringVerificationContext();
 const startupFacts={companyId:scope.companyId,branchId:scope.branchId,assignmentId:scope.assignmentId,userId:scope.userId,role:scope.role,assignmentVersion:scope.assignmentVersion,permissionArgs};
 let current:Awaited<ReturnType<typeof nativePosStartupEntryAutoStatement>>;
 try{
  current=await nativePosStartupEntryAutoStatement(database,{...startupFacts,deployment:{production:process.env.NODE_ENV==='production',engineering:eng?{run:eng.run,sourceFingerprint:eng.sourceFingerprint,softwareVersion:eng.softwareVersion,fileManifestSha256:eng.fileManifestSha256,nativeRoster:eng.nativeRoster??null}:null}});
 }catch(error){
  if(error instanceof ApiError&&error.code==='POS_OWNER_WRITE_INVALID')throw new ApiError(503,'NATIVE_POS_OWNER_UNAVAILABLE','The native POS owner service is unavailable.');
  throw error;
 }
 return current?{revision:createHash('sha256').update(JSON.stringify([scope.companyId,scope.branchId,scope.assignmentId,scope.assignmentVersion,scope.role,iam.identityVersion,iam.roleRevision,iam.hrAppointmentVersion,...capabilities.map(capability=>access[capability].revision)])).digest('hex'),purchasePurpose:'history' as const}:null;
}
