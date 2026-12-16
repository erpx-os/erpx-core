import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { DirectorySelectionRecord } from '@erpx/people-payroll-server/public/directory-projection-contract';
import {nativeOrgUnboundOne} from './native-organization-owner-write';
export function peopleDirectoryHierarchyFacts(database: SqlDatabase) {
    return { readDirectoryFacts10(id: string) {
            return nativeOrgUnboundOne<DirectorySelectionRecord>(database, 'org_read_system_directory_company_node', [id]);
        },
        readDirectoryFacts11(id: string) {
            return nativeOrgUnboundOne<DirectorySelectionRecord>(database, 'org_read_system_directory_position_company', [id]);
        },
        readDirectoryFacts12(id: string) {
            return nativeOrgUnboundOne<DirectorySelectionRecord>(database, 'org_read_system_directory_level_company', [id]);
        },
        readDirectoryFacts13(id: string, kind: "branch" | "department" | "team", kind2: "branch" | "department" | "team") {
            return nativeOrgUnboundOne<DirectorySelectionRecord>(database, 'org_read_system_directory_node_company', [id, kind, kind2]);
        } };
}
