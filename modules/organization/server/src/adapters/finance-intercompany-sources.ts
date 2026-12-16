import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOrgOne} from './native-organization-owner-write';
export function financeIntercompanyActiveCompany(db:SqlDatabase,id:string){return nativeOrgOne<{id:string}>(db,id,'org_read_active_company_by_id',[id]);}
