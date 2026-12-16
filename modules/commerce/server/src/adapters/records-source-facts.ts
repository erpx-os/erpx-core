import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { SourceRow, AuthorizedSourceRecord } from '@erpx/records-server/public/source-record-contract';
import { nativeCommerceGuard, nativeCommerceReadFirst } from './native-commerce-read';
import { COMMERCE_LOCK_ORDER_SHARE, nativeCommerceLock } from './native-commerce-lock';
/** The closed owner source set: only a Commerce order is a native record source. */
type Kind = 'commerce_order';
export function ownedRecordSource(database: SqlDatabase) {
    return { read(a: WorkContext, kind: Kind, id: string) {
        if (kind !== 'commerce_order') return Promise.resolve(null);
        return nativeCommerceReadFirst<SourceRow>('commerce_rd_record_source_order',[id,a.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId,a.assignmentId,a.userId,a.role],database);
    }, guards(a: WorkContext, key: string, source: AuthorizedSourceRecord & {
            kind: Kind;
        }, step: string) {
        if (source.kind !== 'commerce_order') return [];
        return [nativeCommerceLock(COMMERCE_LOCK_ORDER_SHARE,database,[source.id,a.companyId]), nativeCommerceGuard(database,key,step,'commerce_rd_guard_record_source_order',[source.id,a.companyId,source.version,a.branchId,a.branchId,a.departmentId,a.departmentId,a.assignmentId,a.userId,a.role])];
    } };
}
