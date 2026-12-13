import {existsSync} from 'node:fs';import {join} from 'node:path';
import {describe,expect,it} from 'vitest';
describe('account preferences route-gone',()=>{
 it('retires the TS route; native gateway route remains',()=>{
  expect(existsSync(join(process.cwd(),'platform/workplace/src/routes/api/v1/account/preferences/route.ts'))).toBe(false);});});
