/** Retained Executive MCP token resolution. Connection create/list/revoke and the shared request budget are native Runtime routes (`./native-connections`). */
export {findExecutiveToken,resolveExecutivePrincipal,recheckExecutivePrincipal,type TokenRow,type ExecutiveConnectionGrant,type ExecutivePrincipal} from "@erpx/platform-runtime-server/adapters/executive/connections";
