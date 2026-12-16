import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativePpLock} from "@erpx/people-payroll-server/adapters/native-people-payroll-command";
import {PP_LOCK_TABLE_TALENT_HIRE_PEOPLE_SOURCE} from "./pp-lock-tail-r68-native";
/** Only the actual immutable Recruitment consumption receipt identifies this
 * bounded onboarding result. It grants no People directory or Payroll access. */
export function talentHirePeopleSourceReadLocks(database:SqlDatabase){return [nativePpLock(PP_LOCK_TABLE_TALENT_HIRE_PEOPLE_SOURCE,[]).withContext({db:database})];}
