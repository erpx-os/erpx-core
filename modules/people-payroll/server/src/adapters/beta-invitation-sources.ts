import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { executeNativeQuery } from '@erpx/platform-runtime-server/public/native-plan';
import type {PoolClient, QueryResult} from 'pg';
import { nativePeoplePayrollReadPlan } from './native-people-payroll-read';

export function betaInvitationSources(db:SqlDatabase,c?:PoolClient){return {async existingMember(companyId:string,email:string){const plan=await nativePeoplePayrollReadPlan('people_payroll_rd_beta_invitation_existing_member',[companyId,email]);if(!plan)throw new ApiError(503,'PEOPLE_PAYROLL_NATIVE_READ_FAILED','The native People Payroll beta invitation read is unavailable.');return !!(await executeNativeQuery<QueryResult<Record<string,unknown>>>(c!,plan)).rowCount;}};}
