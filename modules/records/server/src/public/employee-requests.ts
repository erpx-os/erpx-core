/** Compatibility entry; its legacy implementation is tracked in ownership.json. */
export { requestVersionGuard, employeeRequestWork, prepareRequestOrderHandoff, requestQuotationSource } from "@erpx/records-server/adapters/employee-requests";
export { nativeRecordsGuard } from "../adapters/native-records-read";
export type { EmployeeRequest, SavedApproval } from "../domain/employee-requests";
