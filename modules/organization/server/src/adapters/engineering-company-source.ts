import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgOne} from './native-organization-owner-write';
export async function engineeringCompanySource(db:SqlDatabase,companyId:string):Promise<boolean>{return !!await nativeOrgOne(db,companyId,'org_read_company_exists',[companyId]);}
