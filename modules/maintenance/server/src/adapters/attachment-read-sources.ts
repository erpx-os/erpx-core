import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {executeNativeFirst} from '@erpx/platform-runtime-server/public/native-plan';
import {maintenancePlan} from './finance-record-sources';
/** The original Files policy may read a retained legacy Work row without a
 * current physical Asset. Observe optional lineage without inventing a join
 * requirement or acquiring the full People/Finance management capability. The
 * fixed image is planned by the native Maintenance registry and executed on the
 * caller's own unit. */
export async function maintenanceAttachmentReadSourceImage(database:SqlDatabase,companyId:string,id:string){
 return executeNativeFirst<string>(database, await maintenancePlan('maintenance_rd_attachment_image',[id,companyId],'read',{companyId}),'image');
}
