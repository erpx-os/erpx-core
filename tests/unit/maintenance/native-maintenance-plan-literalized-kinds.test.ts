import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/maintenance/server/src');
const src = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const plan = src('adapters/finance-record-sources.ts');
const attachment = src('adapters/attachment-read-sources.ts');
const work = src('adapters/work.ts');
const pkg = src('adapters/package-obligations.ts');
const service = src('adapters/attachments-service-facts.ts');
const settlement = src('adapters/asset-settlement-refs.ts');
const finance = src('adapters/finance-record-sources.ts');
const purchase = src('adapters/purchase-sources.ts');
const calendar = src('adapters/calendar-maintenance-facts.ts');
const executive = src('adapters/executive-metric-projections.ts');

// [const name, wire literal, consumer source, quoted literal as written in
// the consumer, bridge BIND_COUNTS entry]
const literalized: ReadonlyArray<readonly [string, string, string, string, string]> = [
    ['MAINTENANCE_RD_ATTACHMENT_IMAGE', 'maintenance_rd_attachment_image', attachment, "'maintenance_rd_attachment_image'", "'maintenance_rd_attachment_image': 2,"],
    ['MAINTENANCE_RD_WORK_ITEMS', 'maintenance_rd_work_items', work, "'maintenance_rd_work_items'", "'maintenance_rd_work_items': 6,"],
    ['MAINTENANCE_RD_WORK_ASSETS', 'maintenance_rd_work_assets', work, "'maintenance_rd_work_assets'", "'maintenance_rd_work_assets': 5,"],
    ['MAINTENANCE_RD_WORK_CONSUMPTIONS', 'maintenance_rd_work_consumptions', work, "'maintenance_rd_work_consumptions'", "'maintenance_rd_work_consumptions': 1,"],
    ['MAINTENANCE_RD_WORK_HISTORY', 'maintenance_rd_work_history', work, "'maintenance_rd_work_history'", "'maintenance_rd_work_history': 1,"],
    ['MAINTENANCE_RD_WORK_DOWNTIME', 'maintenance_rd_work_downtime', work, "'maintenance_rd_work_downtime'", "'maintenance_rd_work_downtime': 12,"],
    ['MAINTENANCE_RD_PACKAGE_FACTS', 'maintenance_rd_package_facts', pkg, '"maintenance_rd_package_facts"', "'maintenance_rd_package_facts': 2,"],
    ['MAINTENANCE_GD_ATTACHMENT_WORK', 'maintenance_gd_attachment_work', service, '"maintenance_gd_attachment_work"', "'maintenance_gd_attachment_work': 3,"],
    ['MAINTENANCE_WR_ATTACHMENT_WORK_VERSION', 'maintenance_wr_attachment_work_version', service, '"maintenance_wr_attachment_work_version"', "'maintenance_wr_attachment_work_version': 3,"],
    ['MAINTENANCE_LK_PACKAGE_SOURCES', 'maintenance_lk_package_sources', pkg, '"maintenance_lk_package_sources"', "'maintenance_lk_package_sources': 0,"],
    ['MAINTENANCE_LK_SETTLEMENT_REFS', 'maintenance_lk_settlement_refs', settlement, '"maintenance_lk_settlement_refs"', "'maintenance_lk_settlement_refs': 0,"],
    ['MAINTENANCE_LK_FINANCE_SOURCES', 'maintenance_lk_finance_sources', finance, '"maintenance_lk_finance_sources"', "'maintenance_lk_finance_sources': 0,"],
    ['MAINTENANCE_LK_PURCHASE_SOURCES', 'maintenance_lk_purchase_sources', purchase, '"maintenance_lk_purchase_sources"', "'maintenance_lk_purchase_sources': 0,"],
    ['MAINTENANCE_RD_CALENDAR_FACTS_TRUE', 'maintenance_rd_calendar_facts_true', calendar, "'maintenance_rd_calendar_facts_true'", "'maintenance_rd_calendar_facts_true': 16,"],
    ['MAINTENANCE_RD_CALENDAR_FACTS_FALSE', 'maintenance_rd_calendar_facts_false', calendar, "'maintenance_rd_calendar_facts_false'", "'maintenance_rd_calendar_facts_false': 16,"],
    ['MAINTENANCE_RD_CALENDAR_FACTS_SHADOW', 'maintenance_rd_calendar_facts_shadow', calendar, "'maintenance_rd_calendar_facts_shadow'", "'maintenance_rd_calendar_facts_shadow': 32,"],
    ['MAINTENANCE_RD_CALENDAR_FACTS_ENFORCED', 'maintenance_rd_calendar_facts_enforced', calendar, "'maintenance_rd_calendar_facts_enforced'", "'maintenance_rd_calendar_facts_enforced': 32,"],
    ['MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_BRANCH', 'maintenance_rd_exec_metric_open_work_orders_open_branch', executive, '"maintenance_rd_exec_metric_open_work_orders_open_branch"', "'maintenance_rd_exec_metric_open_work_orders_open_branch': 5,"],
    ['MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_DEPARTMENT', 'maintenance_rd_exec_metric_open_work_orders_open_department', executive, '"maintenance_rd_exec_metric_open_work_orders_open_department"', "'maintenance_rd_exec_metric_open_work_orders_open_department': 5,"],
    ['MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_DEFAULT', 'maintenance_rd_exec_metric_open_work_orders_open_default', executive, '"maintenance_rd_exec_metric_open_work_orders_open_default"', "'maintenance_rd_exec_metric_open_work_orders_open_default': 5,"],
    ['MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_BRANCH', 'maintenance_rd_exec_metric_open_work_orders_enforced_branch', executive, '"maintenance_rd_exec_metric_open_work_orders_enforced_branch"', "'maintenance_rd_exec_metric_open_work_orders_enforced_branch': 8,"],
    ['MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_DEPARTMENT', 'maintenance_rd_exec_metric_open_work_orders_enforced_department', executive, '"maintenance_rd_exec_metric_open_work_orders_enforced_department"', "'maintenance_rd_exec_metric_open_work_orders_enforced_department': 8,"],
    ['MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_DEFAULT', 'maintenance_rd_exec_metric_open_work_orders_enforced_default', executive, '"maintenance_rd_exec_metric_open_work_orders_enforced_default"', "'maintenance_rd_exec_metric_open_work_orders_enforced_default': 8,"],
    ['MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_BRANCH', 'maintenance_rd_exec_metric_blocked_maintenance_open_branch', executive, '"maintenance_rd_exec_metric_blocked_maintenance_open_branch"', "'maintenance_rd_exec_metric_blocked_maintenance_open_branch': 5,"],
    ['MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_DEPARTMENT', 'maintenance_rd_exec_metric_blocked_maintenance_open_department', executive, '"maintenance_rd_exec_metric_blocked_maintenance_open_department"', "'maintenance_rd_exec_metric_blocked_maintenance_open_department': 5,"],
    ['MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_DEFAULT', 'maintenance_rd_exec_metric_blocked_maintenance_open_default', executive, '"maintenance_rd_exec_metric_blocked_maintenance_open_default"', "'maintenance_rd_exec_metric_blocked_maintenance_open_default': 5,"],
    ['MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_BRANCH', 'maintenance_rd_exec_metric_blocked_maintenance_enforced_branch', executive, '"maintenance_rd_exec_metric_blocked_maintenance_enforced_branch"', "'maintenance_rd_exec_metric_blocked_maintenance_enforced_branch': 8,"],
    ['MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_DEPARTMENT', 'maintenance_rd_exec_metric_blocked_maintenance_enforced_department', executive, '"maintenance_rd_exec_metric_blocked_maintenance_enforced_department"', "'maintenance_rd_exec_metric_blocked_maintenance_enforced_department': 8,"],
    ['MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_DEFAULT', 'maintenance_rd_exec_metric_blocked_maintenance_enforced_default', executive, '"maintenance_rd_exec_metric_blocked_maintenance_enforced_default"', "'maintenance_rd_exec_metric_blocked_maintenance_enforced_default': 8,"],
    ['MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_ASSET', 'maintenance_rd_exec_metric_asset_downtime_open_asset', executive, '"maintenance_rd_exec_metric_asset_downtime_open_asset"', "'maintenance_rd_exec_metric_asset_downtime_open_asset': 9,"],
    ['MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_BRANCH', 'maintenance_rd_exec_metric_asset_downtime_open_branch', executive, '"maintenance_rd_exec_metric_asset_downtime_open_branch"', "'maintenance_rd_exec_metric_asset_downtime_open_branch': 9,"],
    ['MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_DEPARTMENT', 'maintenance_rd_exec_metric_asset_downtime_open_department', executive, '"maintenance_rd_exec_metric_asset_downtime_open_department"', "'maintenance_rd_exec_metric_asset_downtime_open_department': 9,"],
    ['MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_DEFAULT', 'maintenance_rd_exec_metric_asset_downtime_open_default', executive, '"maintenance_rd_exec_metric_asset_downtime_open_default"', "'maintenance_rd_exec_metric_asset_downtime_open_default': 9,"],
    ['MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_ASSET', 'maintenance_rd_exec_metric_asset_downtime_enforced_asset', executive, '"maintenance_rd_exec_metric_asset_downtime_enforced_asset"', "'maintenance_rd_exec_metric_asset_downtime_enforced_asset': 12,"],
    ['MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_BRANCH', 'maintenance_rd_exec_metric_asset_downtime_enforced_branch', executive, '"maintenance_rd_exec_metric_asset_downtime_enforced_branch"', "'maintenance_rd_exec_metric_asset_downtime_enforced_branch': 12,"],
    ['MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_DEPARTMENT', 'maintenance_rd_exec_metric_asset_downtime_enforced_department', executive, '"maintenance_rd_exec_metric_asset_downtime_enforced_department"', "'maintenance_rd_exec_metric_asset_downtime_enforced_department': 12,"],
    ['MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_DEFAULT', 'maintenance_rd_exec_metric_asset_downtime_enforced_default', executive, '"maintenance_rd_exec_metric_asset_downtime_enforced_default"', "'maintenance_rd_exec_metric_asset_downtime_enforced_default': 12,"],
];

describe('native Maintenance plan kinds literalized at their sole consumers', () => {
    test('the literalized const exports are gone and consumers pass literals', () => {
        expect(() => src('adapters/native-maintenance-plan.ts')).toThrow();
        for (const [name, , consumer, quoted] of literalized) {
            expect(plan, name).not.toContain(name);
            expect(consumer, name).not.toContain(name);
            expect(consumer, name).toContain(quoted);
            expect(consumer.match(new RegExp(quoted.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'g')) ?? [], name).toHaveLength(1);
        }
    });

    test('the plan transport keeps literal bind-count keys for every literalized kind', () => {
        for (const [name, literal, , , bindEntry] of literalized) {
            expect(plan, name).toContain(bindEntry);
            expect(plan.match(new RegExp(`'${literal}'`, 'g')) ?? [], name).toHaveLength(1);
        }
        // 37 exported const kinds before the lane623 cutover.
        expect(plan.match(/^export const /gm) ?? []).toHaveLength(0);
    });
});
