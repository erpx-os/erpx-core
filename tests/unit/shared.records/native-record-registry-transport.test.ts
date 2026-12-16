import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const registryHttp = read('modules/records/server/src/adapters/record_registry_http.rs');
const registryPg = read('modules/records/server/src/adapters/record_registry.rs');
const registryPublic = read('modules/records/server/src/public/record_registry.rs');

describe('native Records registry transport retirement', () => {
  it('retires the TypeScript registry client module', () => {
    expect(
      existsSync(resolve(root, 'modules/records/server/src/public/native-record-registry.ts')),
    ).toBe(false);
  });

  it('pins the Rust registry HTTP router and command surface', () => {
    expect(registryHttp).toContain('pub fn records_registry_http_router');
    expect(registryHttp).toContain('pub enum RecordsRegistryHttpCommand');
    expect(registryHttp).toContain('RecordsRegistryHttpRequest');
  });

  it('pins the Rust registry owner repository', () => {
    expect(registryPg).toContain('pub struct PgRecordRegistry');
    expect(registryPublic).toContain('record_registry_list');
    expect(registryPublic).toContain('record_registry_page');
  });
});
