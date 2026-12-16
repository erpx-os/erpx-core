import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgOne} from './native-organization-owner-write';
export function policyOrganizationFacts(db:SqlDatabase){return {readBranchBrand:(facts:{targetId:string;companyId:string;})=>{return nativeOrgOne<Record<string, unknown>>(db,facts.companyId,'org_read_branch_active',[facts.targetId,facts.companyId]);}};}
