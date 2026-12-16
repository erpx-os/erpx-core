/** Legacy shim (S2): canonical home is @erpx/platform-contracts/permissions. Remove when UI consumers migrate. */
export { permissionCatalog, permissionDefinition, builtInPermissions, hasPermission, evaluateAccess, permissionForRoles, workflowPermission, hasWorkflowPermission } from "@erpx/platform-contracts/permissions";
export type { AccessDecision, PermissionActor, PermissionDefinition } from "@erpx/platform-contracts/iam";
