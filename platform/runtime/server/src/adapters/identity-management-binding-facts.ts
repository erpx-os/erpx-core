import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {planRuntimeControlPlane} from './native-runtime-control-plane';
export async function diagnosedHoldingBinding(db: SqlDatabase, slug: string) { const plan = await planRuntimeControlPlane('runtime_rd_holding_binding_by_slug', [slug]); return db.prepare(plan.sql).bind(...plan.values).first<{holding_id: string; status: string}>(); }
export async function onboardingSlugBinding(db: SqlDatabase, slug: string) { const plan = await planRuntimeControlPlane('runtime_rd_holding_slug_exists', [slug]); return db.prepare(plan.sql).bind(...plan.values).first(); }
