import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import {expect,it} from 'vitest';

/** The approval writer was retired when the native Legal command took over;
 * this registered suite now guards the cutover contract instead of the old TS
 * lock-ordering behaviour (owned by the native Rust approval tests). The
 * native action set is pinned Rust-side in domain/legal_records.rs. */
it('routes every approval write to native Legal and no longer exports a TS writer',async()=>{
  const approval=await import('@erpx/legal-server/public/legal/approval');
  expect(approval).not.toHaveProperty('legalApprovalCommand');
  const domain = readFileSync(resolve(__dirname, '../../../modules/legal/server/src/domain/legal_records.rs'), 'utf8');
  for(const action of ['approval.open','approval.decide','approval.reroute'])
    expect(domain).toContain(`"${action}"`);
});
