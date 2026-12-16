import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
export function commercialSeatCutoffDependency(db:SqlDatabase,start:number,end:number){return nativePeoplePayrollReadAll<{dependency:boolean}>('people_payroll_rd_commercial_seat_cutoff_dependency',[end,start,start],db).then(result=>result.results[0]??null);}
