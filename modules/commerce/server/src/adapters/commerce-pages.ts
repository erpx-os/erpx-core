
import { requireCommercePurchasedRead } from "@erpx/commerce-server/adapters/purchase-boundary";

import { commerceFinancePageSources } from "@erpx/finance-server/public/commerce-page-sources";
import { commerceInventoryPageSources } from "@erpx/inventory-server/public/commerce-page-sources";

import { readListPage, readListPageRows } from "@erpx/work-projection-server/public/list-page";
import { nativeCommerceReadAll } from './native-commerce-read';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";

import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";

import { type Row } from "@erpx/commerce-server/application/commerce";

type CommercePageRow = Row & { id: string; page_key: string };
const pageOrder = (a: CommercePageRow, b: CommercePageRow) => {
    const ak = String(a.page_key), bk = String(b.page_key);
    return ak < bk ? -1 : ak > bk ? 1 : a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
};
/** r19: the product page is planned by the mounted owner command-plan port and
 * executed on the caller's unit. The retained TypeScript cursor/limit policy is
 * applied in the same order the retired `WITH list AS (...) WHERE (page_key,id)
 * </> (?,?) ORDER BY page_key,id LIMIT ?` wrapper enforced. */
function nativeProductPage(write: SqlDatabase, actor: WorkContext, policy: {
    scope: unknown;
    cursor?: string;
    descending?: boolean;
    limit?: number;
}) {
    return readListPageRows<CommercePageRow>(policy, async ({ cursor, descending, limit }) => {
        const rows = await nativeCommerceReadAll<CommercePageRow>('commerce_rd_product_page_rows', [actor.companyId], write);
        rows.sort(pageOrder);
        if (descending) rows.reverse();
        const paged = cursor ? rows.filter(row => {
            const cmp = pageOrder(row, { id: cursor.id, page_key: cursor.key } as CommercePageRow);
            return descending ? cmp < 0 : cmp > 0;
        }) : rows;
        return paged.slice(0, limit);
    });
}
/** r20: the warehouse page is planned by the mounted owner command-plan port.
 * Both branch bind positions are filled from the caller and kept distinct. */
function nativeWarehousePage(write: SqlDatabase, actor: WorkContext, policy: {
    scope: unknown;
    cursor?: string;
    descending?: boolean;
    limit?: number;
}) {
    return readListPageRows<CommercePageRow>(policy, async ({ cursor, descending, limit }) => {
        const rows = await nativeCommerceReadAll<CommercePageRow>(
            'commerce_rd_warehouse_page_rows',
            [actor.companyId, actor.branchId, actor.branchId],
            write,
        );
        rows.sort(pageOrder);
        if (descending) rows.reverse();
        const paged = cursor ? rows.filter(row => {
            const cmp = pageOrder(row, { id: cursor.id, page_key: cursor.key } as CommercePageRow);
            return descending ? cmp < 0 : cmp > 0;
        }) : rows;
        return paged.slice(0, limit);
    });
}

/** The orders page executes through the native read-execute route
 * (`commerce_rd_orders_page_rows`); binds keep the retired order. The
 * descending cursor/limit policy is applied in the same order the retired
 * list-page wrapper enforced, as in the product and warehouse pages. */
function nativeOrdersPage(write: SqlDatabase, actor: WorkContext, query: {
    view: string;
    q?: string;
    status?: string;
    startDate?: string;
    endDate?: string;
}, policy: {
    scope: unknown;
    cursor?: string;
}) {
    const search = query.q ?? '';
    return readListPageRows<CommercePageRow>({ ...policy, descending: true }, async ({ cursor, descending, limit }) => {
        const rows = await nativeCommerceReadAll<CommercePageRow>(
            'commerce_rd_orders_page_rows',
            [actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId, query.view, search, search, query.status ?? '', query.status ?? '', query.startDate ?? '', query.startDate ?? '', query.endDate ?? '', query.endDate ?? ''],
            write,
        );
        rows.sort(pageOrder);
        if (descending) rows.reverse();
        const paged = cursor ? rows.filter(row => {
            const cmp = pageOrder(row, { id: cursor.id, page_key: cursor.key } as CommercePageRow);
            return descending ? cmp < 0 : cmp > 0;
        }) : rows;
        return paged.slice(0, limit);
    });
}

export async function commercePages(write: SqlDatabase, actor: WorkContext, query: {
    view: string;
    kind?: string;
    q?: string;
    cursor?: string;
    movementCursor?: string;
    new?: string;
    edit?: string;
    request?: string;
    status?: string;
    startDate?: string;
    endDate?: string;
}) {
    const search = query.q ?? '', branchArgs = [actor.companyId, actor.branchId, actor.branchId];
    const partyKind = query.kind === 'customer' || query.kind === 'supplier' ? query.kind : '';
    const orderView = ['sales', 'quote', 'purchase'].includes(query.view);
    const lists: Record<string, {
        sql: string;
        args: unknown[];
        descending?: boolean;
    }> = {
        products: { sql: 'SELECT	*,sku AS page_key FROM commerce_products WHERE company_id=?', args: [actor.companyId] },
        parties: commerceFinancePageSources.parties(actor.companyId, partyKind),
        warehouses: { sql: 'SELECT	*,name AS page_key FROM commerce_warehouses WHERE company_id=? AND (?::text IS NULL OR branch_id=?)', args: branchArgs },
    };
    const list = orderView ? 'orders' : query.view;
    const pageScope = [actor.companyId, actor.branchId, list, query.view, ...(list === 'parties' ? [partyKind] : []), search, ...(query.status ? [query.status] : []), query.startDate ?? '', query.endDate ?? ''];
    const [page, movementPage] = await Promise.all([
        list === 'orders'
            ? nativeOrdersPage(write, actor, query, { cursor: query.cursor, scope: pageScope })
            : list === 'products'
            ? nativeProductPage(write, actor, { cursor: query.cursor, scope: pageScope })
            : list === 'warehouses'
                ? nativeWarehousePage(write, actor, { cursor: query.cursor, scope: pageScope })
                : list === 'stock'
                    ? readListPage<Row & {
                        id: string;
                        page_key: string;
                    }>(write, { ...(await commerceInventoryPageSources.stock(write, branchArgs)), cursor: query.cursor, scope: pageScope })
                    : readListPage<Row & {
                        id: string;
                        page_key: string;
                    }>(write, { ...lists[list], cursor: query.cursor, scope: pageScope }),
        query.view === 'stock' ? readListPage<Row & {
            id: string;
            page_key: string;
        }>(write, await commerceInventoryPageSources.movements(write, branchArgs, query.movementCursor, [actor.companyId, actor.branchId, 'movements'])) : null,
    ]);
    return { page, movementPage };
}
export async function commerceSalesDocuments(actor: WorkContext, query: { view: "sales" | "quote"; q?: string; status?: string; startDate?: string; endDate?: string; cursor?: string }) {
    requirePermission(actor, "commerce.read");
    const database=(await holdingResources(actor.holdingId)).write;
    await requireCommercePurchasedRead(database,actor,query.view);
    return (await commercePages(database, actor, query)).page;
}
