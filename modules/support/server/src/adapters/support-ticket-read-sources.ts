import type{WorkContext}from '@erpx/identity-access-server/public/authorization';
export const args = (a: WorkContext) => [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId];
