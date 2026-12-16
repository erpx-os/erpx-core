import "server-only";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import {nativeEmployeeRequestDetailVariant,type NativeEmployeeRequestDetail} from '@erpx/records-server/public/native-employee-requests';
import type {EmployeeRequest} from '@erpx/records-server/domain/employee-requests';
import { purchaseRequestProgress } from "@erpx/procurement-server/public/purchase-request-progress";
import { requestApproverLegalName } from "@erpx/people-payroll-server/public/people-app-entrypoint-facts";
import { requestQuotation } from "@erpx/procurement-server/public/people-app-entrypoint-facts";
import { requestPageOptions } from "@erpx/records-server/public/request-page";


type ReadArguments<F extends (...args: never[]) => unknown> = Parameters<F> extends [unknown, ...infer Rest] ? Rest : never;

/** Native composition for presentation readers; the supplied Holding connection stays private. */
export async function recordsPresentationQueries(holdingId: string) {
  const { write } = await holdingResources(holdingId);
  return {
    employeeRequestDetail: async (...args: [actor: Parameters<typeof nativeEmployeeRequestDetailVariant>[0], id: string, cookie?: string | null]) => await nativeEmployeeRequestDetailVariant(args[0], args[1], args[2] ?? null) as unknown as NativeEmployeeRequestDetail,
    purchaseRequestProgress: (...args: ReadArguments<typeof purchaseRequestProgress>) => purchaseRequestProgress(write, ...args),
    requestApproverLegalName: (...args: ReadArguments<typeof requestApproverLegalName>) => requestApproverLegalName(write, ...args),
    requestQuotation: (...args: ReadArguments<typeof requestQuotation>) => requestQuotation(write, ...args),
    requestPageOptions: (...args: ReadArguments<typeof requestPageOptions>) => requestPageOptions(write, ...args),
    getEmployeeRequest: async (...args: [actor: Parameters<typeof nativeEmployeeRequestDetailVariant>[0], id: string, cookie?: string | null]) => (await nativeEmployeeRequestDetailVariant(args[0], args[1], args[2] ?? null, { includeEvidence: false })).request as unknown as EmployeeRequest,
  };
}
