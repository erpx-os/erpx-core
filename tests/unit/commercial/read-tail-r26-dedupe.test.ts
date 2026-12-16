import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');

describe('Commercial read-tail r26 singleton coverage retirement', () => {
  test('the singleton renderer is deleted and the projection names the native kind', () => {
    expect(() => src('commercial-read-tail-r26-sources.ts')).toThrow();
    const projection = src('projection.ts');
    expect(projection).toContain("nativeCommercialOwnerRead('projection.principal-coverage')");
    expect(projection).not.toContain('coverageProbe');
    expect(projection).not.toContain('SELECT since_at FROM billing_principal_status_coverage');
    const seats = src('seats.ts');
    expect(seats).not.toContain('SELECT started_at FROM billing_seat_history_coverage');
    expect(seats).toContain('readNativeSeatHistory');
  });

  test('the two singleton literals remain byte-identical in the native registry', () => {
    const rust = src('../public/native_read.rs');
    expect(rust).toContain('"SELECT since_at FROM billing_principal_status_coverage WHERE singleton=TRUE"');
    expect(rust).toContain('"SELECT started_at FROM billing_seat_history_coverage WHERE singleton=1"');
  });
});
