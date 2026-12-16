import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativePeoplePayrollReadAll} from "./native-people-payroll-read";
import {routePeople as nativeRoutePeople} from "./native-lane-9/person-route-client";
export function workReviewPeopleFacts(db:SqlDatabase){return {
 /** Native lane 9 family 3: the Company-scoped statement, projection and
  * response shape are owned by the Rust axum/sqlx service. No TS SQL remains. */
 routePeople:(companyId:string,ids:string[])=>nativeRoutePeople(db,companyId,ids),
 requester:(companyId:string,userId:string)=>nativePeoplePayrollReadAll<{legal_name:string}>('people_payroll_rd_work_review_requester_legal_name',[companyId,userId],db).then(result=>result.results[0]??null)
};}
