import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {CommercialUsageNode as UsageNode} from "@erpx/commercial-server/public/usage-contract";
import {nativeOrgUnboundAll} from './native-organization-owner-write';
export async function commercialUsageNodes(db:SqlDatabase){return {results:await nativeOrgUnboundAll<UsageNode>(db,'org_read_system_commercial_usage_nodes')};}
