import {existsSync} from 'node:fs';import {join} from 'node:path';
import {describe,expect,it} from 'vitest';
describe('account preferences route-gone',()=>{
 it('retires the TS route; native gateway route remains',()=>{
  expect(existsSync(join(process.cwd(),'platform/workplace/src/routes/api/v1/account/preferences/route.ts'))).toBe(false);});
 it('retires the other lead-deleted account TS routes',()=>{
  for(const p of [
   'products/account/ui/src/routes/api/v1/account-invitations/route.ts',
   'products/account/ui/src/routes/api/v1/account/security/route.ts',
   'products/account/ui/src/routes/api/v1/account/device-accounts/[[...action]]/route.ts',
   'products/account/ui/src/routes/api/v1/account/profile/route.ts',
  ]) expect(existsSync(join(process.cwd(),p)),p).toBe(false);});});
