/** Compatibility entry; its legacy implementation is tracked in ownership.json. */
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { WorkspaceRecord } from "@erpx/records-server/domain/records";
import type { ListPage } from "@erpx/work-projection-server/public/list-page";

/** Type-only compatibility for downstream `typeof` projections; no runtime TypeScript reader remains. */
export declare const recordsPage: (actor: WorkContext, moduleId: string, sectionId: string, query: { q?: string; cursor?: string }) => Promise<ListPage<WorkspaceRecord>>;

export { getRecord, searchReferences } from "../adapters/native-records-operation";
