import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgOne} from './native-organization-owner-write';
import {nativeLane24PosBranchOptions, type Lane24Actor} from './native-lane-24/client';

/**
 * POS organization facts. Branch option lists are owned by the native lane-24
 * router; the caller supplies a WorkContext-derived target. The company name
 * read is owned by the native Organization owner-write kind.
 */
export function PosReadOrganizationFacts(db: SqlDatabase) {
  return {
    readOrganizationNodes1: (facts:{company:string;}) => nativeOrgOne<{display_name:string}>(db, facts.company, 'org_read_node_display_name', [facts.company]),
    readOrganizationNodes2: (
      facts:{company:string;branch:string | null;branch2:string | null;},
      target?: Lane24Actor,
    ) => nativeLane24PosBranchOptions(target, facts.company, facts.branch, facts.branch2),
  };
}
