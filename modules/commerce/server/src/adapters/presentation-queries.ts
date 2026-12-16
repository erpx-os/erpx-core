import "server-only";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { commerceEntrypointFinanceFacts } from "@erpx/finance-server/public/commerce-entrypoint-facts";
import {nativeEmployeeRequestDetailVariant,type NativeEmployeeRequestDetail} from '@erpx/records-server/public/native-employee-requests';
import type {EmployeeRequest} from '@erpx/records-server/public/employee-requests';
import { commerceEntrypointInventoryFacts } from "@erpx/inventory-server/public/commerce-entrypoint-facts";
import { commerceEntrypointRecordFacts } from "@erpx/records-server/public/commerce-entrypoint-facts";

type ReadArguments<F extends (...args: never[]) => unknown> = Parameters<F> extends [unknown, ...infer Rest] ? Rest : never;

/** Native composition for presentation readers; the supplied Holding connection stays private. */
export async function commercePresentationQueries(holdingId: string) {
  const { write } = await holdingResources(holdingId);
  return {
    commerceEntrypointFinanceFacts: (...args: ReadArguments<typeof commerceEntrypointFinanceFacts>) => commerceEntrypointFinanceFacts(write, ...args),
    employeeRequestDetail: async (...args: [actor: Parameters<typeof nativeEmployeeRequestDetailVariant>[0], id: string, cookie?: string | null]) => await nativeEmployeeRequestDetailVariant(args[0], args[1], args[2] ?? null) as unknown as NativeEmployeeRequestDetail,
    commerceEntrypointInventoryFacts: (...args: ReadArguments<typeof commerceEntrypointInventoryFacts>) => commerceEntrypointInventoryFacts(write, ...args),
    commerceEntrypointRecordFacts: (...args: ReadArguments<typeof commerceEntrypointRecordFacts>) => commerceEntrypointRecordFacts(write, ...args),
    getEmployeeRequest: async (...args: [actor: Parameters<typeof nativeEmployeeRequestDetailVariant>[0], id: string, cookie?: string | null]) => (await nativeEmployeeRequestDetailVariant(args[0], args[1], args[2] ?? null, { includeEvidence: false })).request as unknown as EmployeeRequest,
  };
}
