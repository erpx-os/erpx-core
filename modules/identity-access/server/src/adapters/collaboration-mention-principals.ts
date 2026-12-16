import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead } from './native-control-read-plan';
export async function collaborationMentionPrincipals(control: SqlDatabase, ids: string[]) { return (await executeNativeAll<{
    user_id: string;
    display_name: string;
}>(control, await planIdentityControlRead('pc_principal_display_ids', [JSON.stringify(ids)]))).results; }
