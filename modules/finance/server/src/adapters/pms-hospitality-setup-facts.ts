import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeFinanceReadAll } from './native-finance-read';
type Row = Record<string,string|number|boolean|null>;
export function pmsHospitalitySetupFinanceFacts(db: SqlDatabase) {
    return {
        periods: async (facts: {
            company: string;
            date: string;
            date2: string;
        }) => (await nativeFinanceReadAll<Row>('finance_rd_open_period_ids', [facts.company, facts.date, facts.date2], db)).results,
        charts: async (facts: {
            company: string;
        }) => (await nativeFinanceReadAll<Row>('finance_rd_pms_hospitality_active_charts', [facts.company], db)).results,
        accounts: async (facts: {
            company: string;
        }) => (await nativeFinanceReadAll<Row>('finance_rd_pms_hospitality_active_accounts', [facts.company], db)).results
    };
}
