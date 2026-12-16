import {existsSync} from 'node:fs';import {join} from 'node:path';
import {describe,expect,it} from 'vitest';
const retired = [
 "apps/admin/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/admin/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "apps/admin/src/app/api/v1/platform/page-layouts/[pageKey]/route.ts",
 "apps/assets/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/assets/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "apps/finance/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/finance/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "apps/launcher/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/launcher/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "apps/learn/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/learn/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "apps/legal/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/legal/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "apps/manufacturing/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/manufacturing/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "apps/people/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/people/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "apps/projects/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/projects/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "apps/recruit/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/recruit/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "apps/sales/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/sales/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "apps/service/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/service/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "apps/supply/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/supply/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "apps/support/src/app/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "apps/support/src/app/api/v1/me/page-layouts/[pageKey]/route.ts",
 "products/admin/ui/src/routes/api/v1/platform/page-layouts/[pageKey]/route.ts",
 "platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/page-layouts/[pageKey]/route.ts",
 "platform/workplace/src/routes/api/v1/me/page-layouts/[pageKey]/route.ts",
 "modules/work-projection/server/src/adapters/page-layouts.ts",
 "modules/work-projection/server/src/application/page-layouts.ts",
 "modules/work-projection/server/src/public/page-layouts.ts"
];
describe('page-layouts TS routes retired (native PDA routes remain)',()=>{
 it('canonical routes, app re-exports and TS service are gone',()=>{
  for(const p of retired) expect(existsSync(join(process.cwd(),p)),p).toBe(false);});});
