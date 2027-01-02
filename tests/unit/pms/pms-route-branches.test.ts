import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const gone = [
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/pms/route.ts',
  'apps/finance/src/app/api/v1/holdings/[holdingSlug]/pms/route.ts',
  'apps/pms/src/app/api/v1/holdings/[holdingSlug]/pms/route.ts',
];
const registry = () => read('modules/pms/server/src/domain/pms_workspace_command.rs');
const pmsComp = () => read('platform/composition/src/pms.rs');
const http = () => read('modules/pms/server/src/adapters/pms_http.rs');
const composition = () => read('platform/composition/src/private_development_api.rs');
const gateway = () =>
  JSON.parse(read('scripts/local/native-api-paths.json')) as {
    holdingPrefixes: string[];
    holdingPaths: Array<{ method: string; path: string }>;
  };
const notYetNative = (op: string) =>
  expect(registry()).toMatch(new RegExp(`cmd\\("${op}"[^)]*D::NotYetNative`));

describe('PMS /pms route branches (native bare dispatch, base 8daf41628b)', () => {
  it('native bare handler owns GET/POST /pms; TS handler and re-exports deleted, gateway pins the bare path', () => {
    for (const file of gone) expect(existsSync(resolve(root, file)), file).toBe(false);
    const pkg = JSON.parse(read('platform/workplace/package.json')) as {
      exports?: Record<string, string>;
    };
    expect(pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/pms/route']).toBeUndefined();
    expect(http()).toContain('"/api/v1/holdings/{holding_slug}/pms"');
    expect(http()).toContain('get(read_workspace).post(workspace_command)');
    expect(http()).toContain('"PMS_WORKSPACE_UNAVAILABLE"');
    expect(http()).toContain('"PMS_WORKSPACE_COMMAND_UNAVAILABLE"');
    const gw = gateway();
    expect(gw.holdingPaths).toContainEqual({ method: 'GET', path: 'pms' });
    expect(gw.holdingPaths).toContainEqual({ method: 'POST', path: 'pms' });
    expect(gw.holdingPrefixes).not.toContain('pms');
    expect(gw.holdingPrefixes).toContain('pms/reports');
  });

  it('GET rooms/front-desk served by mounted native room-board routes, fail-closed trait defaults', () => {
    const source = http();
    expect(source).toContain('"/api/v1/holdings/{holding_slug}/pms/rooms", get(read_rooms)');
    expect(source).toContain('"/api/v1/holdings/{holding_slug}/pms/front-desk"');
    expect(source).toContain('get(read_front_desk)');
    expect(source).toContain('async fn read_rooms(');
    expect(source).toContain('async fn read_front_desk(');
    expect(composition()).toContain('erpx_pms_server::public::pms_http::pms_http_router(pms_targets)');
    const gw = gateway();
    expect(gw.holdingPaths).toContainEqual({ method: 'GET', path: 'pms/rooms' });
    expect(gw.holdingPaths).toContainEqual({ method: 'GET', path: 'pms/front-desk' });
    expect(read('platform/workplace/src/lib/native-pms.ts')).toContain('process.env.ERPX_NATIVE_PMS_CONFIG');
    expect(read('platform/workplace/src/lib/native-pms.ts')).toContain('native.roomBoard(await headers(), page, input)');
  });

  it('GET workspace served by composition read_pms_workspace for every view; TS pmsWorkspace retained as reference', () => {
    const comp = pmsComp();
    expect(comp).toContain("fn workspace<'a>(");
    expect(comp).toContain('read_pms_workspace(');
    expect(comp).toContain('PmsWorkspaceView::Setup | PmsWorkspaceView::Report');
    expect(comp).toContain('"PMS_BRANCH_REQUIRED"');
    expect(http()).toContain('"PMS_WORKSPACE_UNAVAILABLE"');
    expect(read('modules/pms/server/src/adapters/pms.ts')).toContain(
      'export async function pmsWorkspace(actor: WorkContext, propertyId?: string, includeDayControls = false, frontMode = false, selection?: PmsReadSelection)',
    );
    expect(read('modules/pms/server/src/application/pms.ts')).toContain('async function pmsWorkspace(actor: WorkContext');
  });

  it('POST guest-account family classified GuestAccountNative, charge.import_pos exact-rejected, beta refused', () => {
    expect(registry()).toContain('cmd("guest_account.create", L::Generic, D::GuestAccountNative)');
    expect(registry()).toContain('cmd("guest_account.update", L::Generic, D::GuestAccountNative)');
    expect(registry()).toContain('cmd("charge.add", L::Cashier, D::GuestAccountNative)');
    expect(registry()).toContain('cmd("guest_account.transfer", L::Generic, D::GuestAccountNative)');
    expect(registry()).toContain('D::ExactRejection("PMS_INTERNAL_COMMAND")');
    expect(pmsComp()).toContain('PmsWorkspaceCommandDisposition::GuestAccountNative =>');
    expect(pmsComp()).toContain('workspace_guest_account(');
    expect(pmsComp()).toContain('"PMS_BRANCH_REQUIRED"');
    const command = read('modules/pms/ui/src/adapters/server/native-pms-command.ts');
    for (const op of ['guest_account.create', 'guest_account.update', 'charge.add', 'guest_account.transfer'])
      expect(command).toContain(`'${op}'`);
    expect(command).toContain('process.env.ERPX_NATIVE_PMS_CONFIG !== undefined');
    const gaHttp = read('modules/pms/server/src/adapters/guest_account_http.rs');
    expect(gaHttp).toContain('"/api/v1/holdings/{holding_slug}/pms/guest-account"');
    expect(gaHttp).toContain('post(command)');
    expect(gaHttp).toContain('PmsGuestAccountOperation::ChargeImport');
    expect(gaHttp).not.toContain('attachmentSetIds');
    expect(composition()).toContain('erpx_pms_server::public::guest_account::pms_guest_account_router(');
  });

  it('POST stay.assign/stay.move classified StayRoomNative and dispatched on the bare path (row 2)', () => {
    expect(registry()).toContain('cmd("stay.assign", L::Stay, D::StayRoomNative)');
    expect(registry()).toContain('cmd("stay.move", L::Stay, D::StayRoomNative)');
    expect(pmsComp()).toContain('PmsWorkspaceCommandDisposition::StayRoomNative =>');
    expect(pmsComp()).toContain('workspace_stay_room(');
    const gw = gateway();
    expect(gw.holdingPaths.some((entry) => entry.method === 'POST' && entry.path === 'pms/stay-room')).toBe(true);
    const engine = read('modules/pms/ui/src/lib/pms-engine.ts');
    expect(engine).toContain('case "stay.assign":');
    expect(engine).toContain('case "stay.move":');
    const stayHttp = read('modules/pms/server/src/adapters/stay_room_http.rs');
    expect(stayHttp).toContain('"/api/v1/holdings/{holding_slug}/pms/stay-room"');
    expect(stayHttp).toContain('post(command)');
    expect(composition()).toContain('erpx_pms_server::public::stay_room::pms_stay_room_router(pms_stay_room_targets)');
    const domain = read('modules/pms/server/src/domain/stay_room.rs');
    expect(domain).toContain('"stay.assign" => Some(Self::Assign)');
    expect(domain).toContain('"stay.move" => Some(Self::Move)');
    expect(domain).toContain('"PMS_STAY_ROOM_REQUEST_INVALID"');
    expect(domain).toContain('"PMS_STAY_CLOSED"');
    expect(domain).toContain('"PMS_DEPARTURE_DUE"');
  });

  it('POST 12 room-command ops classified RoomCommandNative and dispatched on the bare path (row 3; task.complete is row 6)', () => {
    expect(registry()).toContain('cmd("room_type.save", L::Inventory, D::RoomCommandNative)');
    expect(registry()).toContain('cmd("room.save", L::Inventory, D::RoomCommandNative)');
    expect(registry()).toContain('cmd("task.create", L::Housekeeping, D::RoomCommandNative)');
    expect(registry()).toContain('cmd("block.create", L::Inventory, D::RoomCommandNative)');
    expect(registry()).toContain('cmd("block.release", L::Inventory, D::RoomCommandNative)');
    expect(pmsComp()).toContain('PmsWorkspaceCommandDisposition::RoomCommandNative =>');
    expect(pmsComp()).toContain('workspace_room_command(');
    const gw = gateway();
    expect(gw.holdingPaths.some((entry) => entry.method === 'POST' && entry.path === 'pms/room-command')).toBe(true);
    const engine = read('modules/pms/ui/src/lib/pms-engine.ts');
    for (const engineCase of ['case "room_type.save":', 'case "room.save":', 'case "task.create":', 'case "block.create":'])
      expect(engine, engineCase).toContain(engineCase);
    const roomHttp = read('modules/pms/server/src/adapters/room_command_http.rs');
    expect(roomHttp).toContain('"/api/v1/holdings/{holding_slug}/pms/room-command"');
    expect(roomHttp).toContain('post(command)');
    expect(composition()).toContain('erpx_pms_server::public::room_command::pms_room_command_router(');
    const domain = read('modules/pms/server/src/domain/room_command.rs');
    expect(domain).toContain('"PMS_ROOM_COMMAND_REQUEST_INVALID"');
    for (const op of ['room_type.save', 'room.dnd', 'task.start', 'maintenance.open', 'block.release'])
      expect(domain).toContain(`"${op}" => Some(Self::`);
  });

  it('POST reservation.cancel classified ReservationNative and dispatched via the cancel decoder (row 4)', () => {
    expect(registry()).toContain('cmd("reservation.cancel", L::Stay, D::ReservationNative)');
    expect(pmsComp()).toContain('PmsWorkspaceCommandDisposition::ReservationNative =>');
    expect(pmsComp()).toContain('decode_reservation_cancel_command');
    expect(pmsComp()).toContain('workspace_reservation_cancel(');
    const gw = gateway();
    expect(gw.holdingPaths.some((entry) => entry.method === 'POST' && entry.path === 'pms/reservation')).toBe(true);
    const engine = read('modules/pms/ui/src/lib/pms-engine.ts');
    expect(engine).toContain('case "reservation.cancel":');
    const resHttp = read('modules/pms/server/src/adapters/reservation_http.rs');
    expect(resHttp).toContain('"/api/v1/holdings/{holding_slug}/pms/reservation"');
    expect(resHttp).toContain('post(command)');
    expect(composition()).toContain('erpx_pms_server::public::reservation::pms_reservation_router(');
    const domain = read('modules/pms/server/src/domain/reservation.rs');
    expect(domain).toContain('"PMS_RESERVATION_REQUEST_INVALID"');
    expect(domain).toContain('"PMS_RESERVATION_CLOSED"');
    expect(domain).toContain('"PMS_ALREADY_CHECKED_IN"');
    expect(domain).toContain('"PMS_FEE_ACCOUNT_REQUIRED"');
    expect(domain).toContain('"reservation.cancel" => Some(Self::Cancel)');
  });

  it('POST reservation.change unclassified on the bare path, unknown-operation 404; Rust subpath parses Change (row 5)', () => {
    expect(read('modules/pms/ui/src/lib/pms-engine.ts')).not.toContain('"reservation.change"');
    expect(read('modules/pms/ui/src/lib/pms-engine.ts')).toContain('"PMS_UNKNOWN_OPERATION"');
    expect(registry()).not.toContain('"reservation.change"');
    expect(pmsComp()).toContain('let Some(classified) = classify(request.operation) else {');
    expect(pmsComp()).toContain('"PMS_UNKNOWN_OPERATION"');
    const resHttp = read('modules/pms/server/src/adapters/reservation_http.rs');
    expect(resHttp).toContain('PmsReservationOperation::Change');
    expect(resHttp).toContain('PmsReservationCommandInput::Change');
    expect(composition()).toContain('erpx_pms_server::public::reservation::pms_reservation_router(');
    const domain = read('modules/pms/server/src/domain/reservation.rs');
    expect(domain).toContain('"reservation.change" => Some(Self::Change)');
    expect(domain).toContain('"PMS_CONTACT_HOTEL"');
    expect(domain).toContain('"PMS_ALREADY_CHECKED_IN"');
  });

  it('POST task.complete classified RoomCommandNative on the bare path; attachment binding stays TS-only (row 6)', () => {
    expect(registry()).toContain('cmd("task.complete", L::Housekeeping, D::RoomCommandNative)');
    expect(pmsComp()).toContain('PmsWorkspaceCommandDisposition::RoomCommandNative =>');
    const application = read('modules/pms/server/src/application/pms.ts');
    expect(application).toContain('!["task.complete", "lost.release", "ota.settle"].includes(op)');
    expect(application).toContain('targetType: "pms_task"');
    expect(application).toContain('bindingType: "pms_task_completion"');
    const engine = read('modules/pms/ui/src/lib/pms-engine.ts');
    expect(engine).toContain('case "task.start":');
    expect(engine).toContain('case "task.complete": {');
    const roomHttp = read('modules/pms/server/src/adapters/room_command_http.rs');
    expect(roomHttp).toContain('PmsRoomCommandOperation::TaskStart | PmsRoomCommandOperation::TaskComplete');
    expect(roomHttp).toContain('PmsRoomCommandInput::TaskComplete');
    expect(roomHttp).toContain('"/api/v1/holdings/{holding_slug}/pms/room-command"');
    expect(roomHttp).toContain('post(command)');
    expect(roomHttp).not.toContain('attachment');
    expect(composition()).toContain('erpx_pms_server::public::room_command::pms_room_command_router(');
    const domain = read('modules/pms/server/src/domain/room_command.rs');
    expect(domain).toContain('"task.complete" => Some(Self::TaskComplete)');
    expect(domain).toContain('Self::TaskComplete =>');
    expect(domain).toContain('"PMS_CHECKLIST_REQUIRED"');
    expect(domain).toContain('"PMS_CLEANING_STALE"');
    expect(domain).toContain('"PMS_TASK_ASSIGNMENT"');
    expect(domain).toContain('"PMS_DND"');
    expect(domain).not.toContain('attachment');
  });

  it('POST bare dispatch fails closed: unknown 404, provider 409, exact rejections, unavailable fallback', () => {
    const comp = pmsComp();
    expect(comp).toContain('let Some(classified) = classify(request.operation) else {');
    expect(comp).toContain('"PMS_UNKNOWN_OPERATION"');
    expect(comp).toContain('PmsWorkspaceCommandDisposition::ExactRejection(code) =>');
    expect(comp).toContain('PmsWorkspaceCommandDisposition::ProviderInternal');
    expect(comp).toContain('"PMS_PROVIDER_AUTHORITY"');
    expect(comp).toContain('"PMS_WORKSPACE_COMMAND_UNAVAILABLE"');
    expect(registry()).toContain('D::ExactRejection("PMS_INTERNAL_COMMAND")');
    expect(registry()).toContain('D::ExactRejection("PMS_CORRECTION_REQUEST_REQUIRED")');
    const application = read('modules/pms/server/src/application/pms.ts');
    expect(application).toContain('if (op === "charge.import_pos")');
    expect(application).toContain('"PMS_INTERNAL_COMMAND"');
    expect(application).toContain("'refund.request', 'refund.approve', 'refund.reject', 'refund.pay'");
    expect(application).toContain('op === "booking.save" && s.property.config.booking?.published');
    expect(read('modules/pms/server/src/adapters/pms.ts')).toContain(
      'export function pmsCommand(db: TransactionalSqlDatabase, actor: WorkContext, raw: unknown, key: string, worker = false)',
    );
  });

  it('row 7 pin: reservation.create flipped on bare dispatch; night.start/resume native, night.step worker-only; GET workspace serves every view', () => {
    expect(registry()).toContain('cmd("reservation.create", L::Reservation, D::ReservationNative)');
    expect(registry()).toContain('cmd("night.start", L::Night, D::NightAuditNative)');
    expect(registry()).toContain('cmd("night.resume", L::Night, D::NightAuditNative)');
    expect(registry()).toContain('D::ExactRejection("PMS_WORKER_ONLY")');
    const application = read('modules/pms/server/src/application/pms.ts');
    for (const code of ['PMS_CURRENCY_SETUP_REQUIRED', 'MANUAL_RATE_REQUIRED', 'PMS_CAMPAIGN_UNKNOWN'])
      expect(application).toContain(code);
    const engine = read('modules/pms/ui/src/lib/pms-engine.ts');
    expect(engine).toContain('"PMS_QUOTE_CHANGED"');
    expect(engine).toContain('bookingPolicy: quoted.policy');
    expect(application).toContain("if (op === 'reservation.create'");
    const guards = read('modules/pms/server/src/application/reservation.rs');
    expect(guards).toContain('create_pre_plan_guards');
    for (const code of ['PMS_CURRENCY_SETUP_REQUIRED', 'MANUAL_RATE_REQUIRED', 'PMS_CAMPAIGN_UNKNOWN'])
      expect(guards, code).toContain(code);
    const domain = read('modules/pms/server/src/domain/reservation.rs');
    for (const token of ['PMS_QUOTE_CHANGED', 'payment_pending', 'bookingPolicy'])
      expect(domain, token).toContain(token);
    const resHttp = read('modules/pms/server/src/adapters/reservation_http.rs');
    expect(resHttp).toContain('PmsReservationOperation::Create');
    for (const token of ['payment_pending', 'currency']) expect(resHttp, token).toContain(token);
    const comp = pmsComp();
    expect(comp).toContain('fn workspace_command');
    expect(comp).toContain('request.operation == "reservation.create"');
    expect(comp).toContain('workspace_reservation_create');
    expect(comp).toContain('PmsWorkspaceCommandDisposition::NightAuditNative =>');
    expect(comp).toContain('workspace_night_audit(');
    expect(comp).toContain('"PMS_WORKSPACE_COMMAND_UNAVAILABLE"');
    const nightDomain = read('modules/pms/server/src/domain/night_audit.rs');
    expect(nightDomain).toContain('"night.start" => Some(Self::Start)');
    expect(nightDomain).toContain('"night.resume" => Some(Self::Resume)');
    expect(existsSync(resolve(root, 'modules/pms/server/src/adapters/night_audit_http.rs'))).toBe(true);
    expect(comp).toContain('PmsNightAuditHttpBackend');
    expect(read('platform/composition/src/native_lane_mounts.rs')).toContain('pms_night_audit_router');
    expect(composition()).not.toContain('night_audit');
    expect(comp).toContain("fn workspace<'a>(");
    expect(comp).toContain('PmsWorkspaceView::Setup | PmsWorkspaceView::Report');
    expect(comp).toContain('read_pms_workspace(');
    expect(http()).toContain('"PMS_WORKSPACE_UNAVAILABLE"');
  });

  it('row 8 pin: refreshed census — every retained op classified in the registry; NotYetNative subset fails closed', () => {
    const reg = registry();
    for (const op of [
      'stay.check_in',
      'stay.check_out',
      'stay.cancel',
      'payment.receive',
      'payment.deposit',
      'refund.request',
      'refund.approve',
      'refund.pay',
      'guest_account.close',
      'guest_account.merge',
      'shift.open',
      'shift.close',
      'cash.move',
      'credit.request',
      'property.create',
      'property.save',
      'rate.save',
      'accounting.save',
      'accounting.bootstrap',
      'booking.save',
      'linen.wash',
      'lost.release',
      'lost.save',
      'minibar.charge',
      'supply.consume',
      'ota.settle',
      'charge.correction.request',
      'payment.verify_transfer',
    ])
      expect(reg, op).toContain(`"${op}"`);
    for (const op of [
      'payment.receive',
      'payment.deposit',
      'refund.request',
      'refund.approve',
      'refund.pay',
      'ota.settle',
      'charge.correction.request',
      'payment.verify_transfer',
    ])
      notYetNative(op);
    expect(registry()).toContain('cmd("guest_account.close", L::Cashier, D::GuestAccountNative)');
    expect(registry()).toContain('cmd("guest_account.merge", L::Generic, D::GuestAccountNative)');
    expect(registry()).toContain('cmd("stay.check_in", L::Stay, D::StayLifecycleNative)');
    expect(registry()).toContain('cmd("credit.request", L::Generic, D::CashierNative)');
    expect(registry()).toContain('cmd("property.create", L::PropertyCreate, D::PropertyNative)');
    expect(pmsComp()).toContain('PmsWorkspaceCommandDisposition::CashierNative =>');
    expect(pmsComp()).toContain('PmsWorkspaceCommandDisposition::StayLifecycleNative =>');
    expect(pmsComp()).toContain('PmsWorkspaceCommandDisposition::PropertyNative =>');
    expect(pmsComp()).toContain('"PMS_WORKSPACE_COMMAND_UNAVAILABLE"');
    expect(read('modules/pms/server/src/adapters/reservation_http.rs')).toContain('PmsReservationOperation::Create');
    expect(read('modules/pms/server/src/application/reservation.rs')).toContain('create_pre_plan_guards');
    expect(pmsComp()).toContain('workspace_reservation_create');
    expect(existsSync(resolve(root, 'modules/pms/server/src/adapters/night_audit_http.rs'))).toBe(true);
    expect(pmsComp()).toContain('PmsNightAuditHttpBackend');
    expect(read('platform/composition/src/native_lane_mounts.rs')).toContain('pms_night_audit_router');
    expect(composition()).not.toContain('night_audit');
    expect(http()).toContain('"PMS_WORKSPACE_UNAVAILABLE"');
    expect(http()).toContain('"PMS_WORKSPACE_COMMAND_UNAVAILABLE"');
    expect(pmsComp()).toContain("fn workspace<'a>(");
    expect(pmsComp()).toContain('PmsWorkspaceView::Setup | PmsWorkspaceView::Report');
    expect(pmsComp()).toContain('read_pms_workspace(');
    expect(pmsComp()).toContain('fn workspace_command');
    for (const file of [
      'modules/pms/server/src/adapters/room_command_http.rs',
      'modules/pms/server/src/domain/room_command.rs',
    ])
      expect(read(file), file).not.toContain('attachment');
    expect(registry()).toContain('D::ExactRejection("PMS_INTERNAL_COMMAND")');
  });

  it('row 9 pin: refreshed full census — every retained op classified in the registry; NotYetNative subset fails closed', () => {
    const reg = registry();
    for (const op of [
      'accounting.approve',
      'accounting.save',
      'accounting.bootstrap',
      'booking.cancellation_fee',
      'booking.retry_email',
      'booking.save',
      'booking_fees.approve',
      'booking_fees.prepare',
      'cash.move',
      'charge.correction.request',
      'charge.correction.review',
      'charge.reverse',
      'credit.approve',
      'credit.reject',
      'credit.request',
      'guest.save',
      'guest.service_request',
      'guest_account.close',
      'guest_account.credit',
      'guest_account.merge',
      'item.save',
      'linen.clean',
      'linen.issue',
      'linen.loss',
      'linen.receive',
      'linen.return',
      'linen.wash',
      'lost.release',
      'lost.save',
      'minibar.charge',
      'online_accounting.approve',
      'online_accounting.prepare',
      'ota.settle',
      'payment.apply_deposit',
      'payment.deposit',
      'payment.receive',
      'payment.request_transfer',
      'payment.cancel_transfer',
      'payment.verify_transfer',
      'payment.stripe',
      'payment.stripe_deposit',
      'payment.stripe_refund',
      'payment.stripe_deposit_refund',
      'payment.refund_reserve',
      'property.create',
      'property.enable',
      'property.save',
      'rate.calendar',
      'rate.save',
      'refund.approve',
      'refund.pay',
      'refund.reject',
      'refund.request',
      'reservation.no_show',
      'shift.close',
      'shift.open',
      'shift.review',
      'stay.cancel',
      'stay.change_dates',
      'stay.check_in',
      'stay.check_out',
      'stay.guest',
      'stay.no_show',
      'stay.preview_checkout',
      'stay.replace',
      'stay.upgrade',
      'supply.consume',
    ])
      expect(reg, op).toContain(`"${op}"`);
    for (const op of [
      'stay.upgrade',
      'stay.change_dates',
      'payment.receive',
      'payment.deposit',
      'payment.apply_deposit',
      'payment.verify_transfer',
      'payment.request_transfer',
      'payment.cancel_transfer',
      'refund.request',
      'refund.approve',
      'refund.reject',
      'refund.pay',
      'charge.correction.request',
      'charge.correction.review',
      'ota.settle',
    ])
      notYetNative(op);
    expect(registry()).toContain('cmd("guest_account.close", L::Cashier, D::GuestAccountNative)');
    expect(registry()).toContain('cmd("guest_account.credit", L::Generic, D::GuestAccountNative)');
    expect(registry()).toContain('cmd("guest_account.merge", L::Generic, D::GuestAccountNative)');
    expect(read('modules/pms/server/src/domain/refund.rs')).toContain('"payment.unallocated"');
    expect(registry()).toContain('cmd("stay.route_guest_account", L::Stay, D::StayLifecycleNative)');
    expect(read('modules/pms/server/src/adapters/reservation_http.rs')).toContain('PmsReservationOperation::Create');
    expect(composition()).toContain('erpx_pms_server::public::reservation::pms_reservation_router(');
    const application = read('modules/pms/server/src/application/pms.ts');
    for (const code of ['PMS_CURRENCY_SETUP_REQUIRED', 'MANUAL_RATE_REQUIRED', 'PMS_CAMPAIGN_UNKNOWN'])
      expect(application, code).toContain(code);
    const engine = read('modules/pms/ui/src/lib/pms-engine.ts');
    expect(engine).toContain('"PMS_QUOTE_CHANGED"');
    expect(engine).toContain('paymentPending');
    expect(engine).toContain('bookingPolicy: quoted.policy');
    const guards = read('modules/pms/server/src/application/reservation.rs');
    expect(guards).toContain('create_pre_plan_guards');
    for (const code of ['PMS_CURRENCY_SETUP_REQUIRED', 'MANUAL_RATE_REQUIRED', 'PMS_CAMPAIGN_UNKNOWN'])
      expect(guards, code).toContain(code);
    const reservationDomain = read('modules/pms/server/src/domain/reservation.rs');
    for (const token of ['PMS_QUOTE_CHANGED', 'payment_pending', 'bookingPolicy'])
      expect(reservationDomain, token).toContain(token);
    const reservationHttp = read('modules/pms/server/src/adapters/reservation_http.rs');
    for (const token of ['payment_pending', 'currency']) expect(reservationHttp, token).toContain(token);
    const comp = pmsComp();
    expect(comp).toContain('fn workspace_command');
    expect(comp).toContain('"reservation.create"');
    expect(comp).toContain('workspace_reservation_create');
    const nightDomain = read('modules/pms/server/src/domain/night_audit.rs');
    expect(nightDomain).toContain('"night.start" => Some(Self::Start)');
    expect(nightDomain).toContain('"night.resume" => Some(Self::Resume)');
    expect(nightDomain).toContain('"night.step" => Some(Self::Step)');
    expect(existsSync(resolve(root, 'modules/pms/server/src/adapters/night_audit_http.rs'))).toBe(true);
    expect(comp).toContain('PmsNightAuditHttpBackend');
    expect(read('platform/composition/src/native_lane_mounts.rs')).toContain('pms_night_audit_router');
    expect(composition()).not.toContain('night_audit');
    expect(http()).toContain('"PMS_WORKSPACE_UNAVAILABLE"');
    expect(http()).toContain('"PMS_WORKSPACE_COMMAND_UNAVAILABLE"');
    expect(comp).toContain("fn workspace<'a>(");
    expect(comp).toContain('PmsWorkspaceView::Setup | PmsWorkspaceView::Report');
    expect(comp).toContain('read_pms_workspace(');
    expect(application).toContain('expectedTargetVersion: targetRecord?.version');
    expect(application).toContain('bindingType: "pms_task_completion"');
    for (const file of [
      'modules/pms/server/src/adapters/room_command_http.rs',
      'modules/pms/server/src/domain/room_command.rs',
    ])
      expect(read(file), file).not.toContain('attachment');
    expect(registry()).toContain('D::ExactRejection("PMS_INTERNAL_COMMAND")');
  });

  it('census only: public-booking producers and refund() are separate native subpaths, not the bare workspace route', () => {
    for (const file of gone) expect(existsSync(resolve(root, file)), file).toBe(false);
    const source = http();
    for (const sub of ['public-booking/quote', 'public-booking/offers', 'public-booking/reservations', 'booking-refunds'])
      expect(source).toContain(`/pms/${sub}`);
    expect(source).toContain('"PMS_REFUND_UNAVAILABLE"');
    expect(source).toContain('"PMS_PUBLIC_QUOTE_UNAVAILABLE"');
    const comp = pmsComp();
    expect(comp).toContain('pub fn booking_mail_config(origin: String)');
    expect(comp).toContain('std::env::var("BETTER_AUTH_SECRET")');
    expect(comp).toContain('std::env::var("RESEND_FROM")');
    expect(comp).toContain('fn refund<');
  });
});
