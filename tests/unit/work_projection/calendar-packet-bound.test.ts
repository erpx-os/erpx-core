import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const index = read('modules/work-projection/server/src/application/calendar/index.ts');
const layer = read('modules/work-projection/server/src/application/calendar/customer-followups.ts');
const facts = read('modules/sales/server/src/adapters/calendar-customer-followups-facts.ts');
const transport = read('modules/sales/server/src/adapters/native-sales-read.ts');
const execute = read('modules/sales/server/src/adapters/native_lane_30/read_execute.rs');

describe('calendar packet bound (W-CAL)', () => {
  test('packet total flows uncapped to the sales seam; per-execute pages stay at most 500', () => {
    // Index packet size is the caller-visible total (cursor+limit+1,
    // schema maximum 10000+200+1); it is not a per-execute LIMIT.
    expect(index).toContain('const take = q.cursor + q.limit + 1');
    expect(layer).toContain('value11: limit');
    // Per-execute bound lives at the sales packet seam: each Rust
    // read-execute binds at most 500 rows (capped by the remaining
    // packet total) and loops on the (due_date,id) cursor.
    expect(facts).toContain('nativeSalesReadRows<Row>(kind,[...binds,due,due,cursor,size])');
    expect(facts).toContain('Math.min(500,facts.value11-rows.length)');
    expect(facts).not.toContain('nativeSalesReadAll');
    // Transport cap both sides of the wire.
    expect(transport).toContain('rows.length > 500');
    expect(execute).toContain('const MAX_ROWS: usize = 500;');
    // The three calendar kinds ride the bounded execute allow-list.
    expect(execute).toContain('READ_EXECUTE_KINDS: [&str; 46]');
    expect(execute).toContain('"sales_rd_calendar_followups_true"');
    expect(execute).toContain('"sales_rd_calendar_followups_purchase_read"');
    expect(execute).toContain('"sales_rd_calendar_followups_purchase_deny"');
  });
});
