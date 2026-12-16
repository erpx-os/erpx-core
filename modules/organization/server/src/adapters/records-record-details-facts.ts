import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";
import {type Row} from '@erpx/commerce-server/public/commerce';
import {nativeOrgOne} from './native-organization-owner-write';
export function RecordDetailsOrganizationFacts(database: SqlDatabase) { return { readCommerceMasterDetailRow3(id: string, companyId: string, branchId: string | null, branchId2: string | null) { return nativeOrgOne<Row>(database, companyId, 'record_details_commerce_warehouse', [id, companyId, branchId, branchId2]); } }; }
