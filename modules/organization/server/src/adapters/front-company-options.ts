import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgAll} from './native-organization-owner-write';
export async function frontActiveCompanies(db:SqlDatabase,ids:string[]){if(!ids.length)return [];return nativeOrgAll<{id:string;slug:string}>(db,ids[0],'front_active_companies',ids);}
