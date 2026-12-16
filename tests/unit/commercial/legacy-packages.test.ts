import { expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
it('TS legacy-packages retired; Rust legacy_package_preview owns the preview', () => {
  expect(existsSync(resolve(__dirname, '../../../modules/commercial/server/src/domain/legacy-packages.ts'))).toBe(false);
  expect(existsSync(resolve(__dirname, '../../../modules/commercial/server/src/public/rules/legacy-packages.ts'))).toBe(false);
  const rs = readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/domain/legacy_packages.rs'), 'utf8');
  expect(rs).toContain('pub fn legacy_package_preview(');
  expect(rs).toContain('fn legacy_module_packages(');
  expect(rs).toContain('UNMAPPED_LEGACY_MODULE');
  expect(rs).toContain('STALE_LEGACY_PREVIEW');
});

import {workforceSelfServiceEntry} from '@erpx/people-payroll-server/public/rules/self-service-product-entry';
import {recordSections,defaultRecordSection} from '@erpx/records-ui/lib/record-route-definitions';
it('classifies only the original personal Leave and Overtime Work pages without changing their People owner or granting a management prefix',()=>{
 expect(workforceSelfServiceEntry('leave')).toEqual({kind:'leave',view:'list'});expect(workforceSelfServiceEntry('leave/new')).toEqual({kind:'leave',view:'new'});expect(workforceSelfServiceEntry('overtime')).toEqual({kind:'overtime',view:'list'});expect(workforceSelfServiceEntry('overtime/new')).toEqual({kind:'overtime',view:'new'});
 for(const suffix of ['', '/overview']){expect(workforceSelfServiceEntry('tasks/people_payroll/native-leave'+suffix)).toEqual({kind:'leave-record',id:'native-leave'});expect(workforceSelfServiceEntry('overtime/native-overtime'+suffix)).toEqual({kind:'overtime-record',id:'native-overtime'});}
 expect(recordSections.leave??[defaultRecordSection('leave')]).toEqual(['overview']);expect(recordSections.overtime??[defaultRecordSection('overtime')]).toEqual(['overview']);
 for(const path of ['tasks','tasks/people_payroll','tasks/finance/private','leave/admin','leave/foreign','leave/new/overview','overtime/private/history','overtime/private/approve','tasks/people_payroll/private/files','tasks/people_payroll/new','tasks/people_payroll/..','tasks/people_payroll/private?foreign=1','overtime/private#secret','/leave','https://foreign.test/leave'])expect(workforceSelfServiceEntry(path)).toBeNull();
});
