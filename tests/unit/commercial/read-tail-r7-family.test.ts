import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');
const lane37 = () => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters/native_lane_37/domain.rs'), 'utf8');

describe('Commercial read-tail r7 seat snapshot retirement (r2 read-execute)', () => {
  test('the seat snapshot and summary reads execute natively in lane 37', () => {
    expect(() => src('commercial-read-tail-r7-sources.ts')).toThrow();
    const seats = src('seats.ts');
    expect(seats).toContain('readNativeSeatSummary');
    expect(seats).not.toContain("nativeCommercialOwnerRead('projection.seat-snapshot')");
    expect(seats).not.toContain("nativeCommercialOwnerRead('projection.seat-summary-rows')");
    expect(seats).not.toContain('COMMERCIAL_RD_SEAT_');
    expect(seats).not.toContain('holdingMonthReadSql');
    expect(seats).not.toContain('SELECT snapshot_id,seat_coverage');
    expect(seats).not.toContain('SELECT intervals_json');
  });

  test('the exact seat bytes execute owner-side with two binds', () => {
    const owner = lane37();
    expect(owner).toContain('"SELECT snapshot_id,seat_coverage,seat_source_count FROM billing_usage_snapshots WHERE holding_id=$1 AND month=$2"');
    expect(owner).toContain('"SELECT intervals_json::text intervals_json,snapshot_id FROM billing_seat_usage WHERE holding_id=$1 AND month=$2"');
  });
});
