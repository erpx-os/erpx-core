import "server-only";
import {createHash} from "node:crypto";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {access} from "@erpx/legal-server/adapters/legal/access";
import {legalApprovalFacts} from "@erpx/workflow-server/public/legal-approval-facts";
import {currentApproval} from '@erpx/workflow-server/public/approval-planning';
import {createLegalApprovalReadApplication} from "@erpx/legal-server/application/approval";
function application(db:SqlDatabase,a:WorkContext){const workflow=legalApprovalFacts(db);
return createLegalApprovalReadApplication({actor:a,hash:value=>createHash("sha256").update(value).digest("hex"),access:(id,p)=>access(db,a,id,p),error:(status,code,message)=>new ApiError(status,code,message),repository:{
routeSteps:facts=>workflow.routeSteps(facts),
decisionHistory:facts=>workflow.decisionHistory(facts),
currentApproval:(id,companyId)=>currentApproval(db,"legal",id,companyId),
}});}
export function legalApprovalView(db:SqlDatabase,a:WorkContext,id:string){return application(db,a).legalApprovalView(id);}
