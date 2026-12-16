import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOrgOne} from './native-organization-owner-write';
export function companySource(database:SqlDatabase){return {company(companyId:string){return nativeOrgOne<{display_name:string}>(database,companyId,'org_read_company_display_name',[companyId]);}};}
