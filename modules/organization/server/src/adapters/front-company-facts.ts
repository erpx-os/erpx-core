import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgOne,nativeOrgUnboundOne} from "./native-organization-owner-write";
export function frontCompanyFacts(db:SqlDatabase){return {
async companyBrand(companySlug:string){return nativeOrgUnboundOne<{
    id: string;
    slug: string;
    display_name: string;
    short_name: string | null;
    accent_color: string | null;
    logo_attachment_id: string | null;
    logo_publication_id:string|null;
  }>(db,'front_company_brand_by_slug',[companySlug]);},
async branch(companyId:string,value:string){return nativeOrgOne<{slug:string}>(db,companyId,'front_company_branch_slug',[companyId,value]);},
async department(companyId:string,value:string){return nativeOrgOne<{slug:string}>(db,companyId,'front_company_department_slug',[companyId,value]);},
async branchDepartment(companyId:string,value:string,value2:string){return nativeOrgOne<{ slug: string; branch_slug: string }>(db,companyId,'front_company_branch_department_slug',[companyId,value,value2]);},
async actorCompany(companyId:string,companyId2:string){return nativeOrgOne<{slug:string}>(db,companyId,'front_company_actor_slug',[companyId,companyId2]);}
};}
