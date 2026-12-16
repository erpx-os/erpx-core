import "server-only";
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead } from './native-control-read-plan';
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {LegalPeopleQuery,LegalPerson} from "@erpx/legal-server/public/legal/people-contract";
export async function legalPeopleSource(db:SqlDatabase,a:WorkContext,q:LegalPeopleQuery,scope:{branch:string|null;department:string|null;permission:string|null;itemId:string|null}):Promise<LegalPerson[]>{return (await executeNativeAll<{id:string;name:string;role:string}>(db, await planIdentityControlRead('pc_legal_people_source', [a.companyId,scope.branch,scope.department,scope.permission,scope.branch,scope.department,scope.permission,scope.permission,q.role??null,q.role??null,q.search,q.search,scope.itemId,q.purpose,scope.itemId]))).results;}
