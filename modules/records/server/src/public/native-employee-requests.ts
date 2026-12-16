//! Retained server transport for the native Records employee-request routes.
//! Replaces public/native-employee-request-http barrel (F10): detail/override clients
//! stay in place; Act extracted to native-employee-request-act/client.ts; Save dies with W1.
export { nativeEmployeeRequestDetailVariant, type NativeEmployeeRequestDetailVariant } from "../adapters/native-employee-request-detail/client";
export { nativeEmployeeRequestOverride, type NativeEmployeeRequestOverride, type NativeOverrideRequest } from "../adapters/native-employee-request-override/client";
export { nativeEmployeeRequestAct } from "../adapters/native-employee-request-act/client";

import type { NativeEmployeeRequestDetailVariant } from "../adapters/native-employee-request-detail/client";
import type { EmployeeRequest } from "@erpx/records-server/domain/employee-requests";
import type { RequestItem } from "@erpx/people-payroll-ui/lib/employee-services";

/** Typed projection of the native detail reply for read-side consumers. */
export type NativeEmployeeRequestDetail = Omit<NativeEmployeeRequestDetailVariant, 'request' | 'items' | 'actions'> & {
  request: EmployeeRequest;
  items: RequestItem[];
  actions: string[];
  blockedReason: string | null;
  responsibleQueue: string;
  assigneeName: string | null;
  nextAction: string;
  handlers: readonly Record<string, unknown>[];
  approvers: readonly string[];
  events: readonly Record<string, unknown>[];
  attachments: readonly {id:string;original_name:string;media_type?:string|null;bytes?:number|null;purpose?:string;revision?:number;checksum_sha256?:string}[];
  children: readonly Record<string, unknown>[];
  relationship: { own: boolean; assigned: boolean; approval: boolean; team: boolean };
};
