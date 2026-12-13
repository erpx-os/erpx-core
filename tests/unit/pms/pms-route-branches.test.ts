import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routePath = 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/pms/route.ts';
const route = () => read(routePath);
const composition = () => read('platform/composition/src/private_development_api.rs');

describe('PMS /pms route branches (retention pin, base 8daf41628b)', () => {
  it('keeps the shared handler and both in-scope app re-exports because no branch is gateway-routable yet', () => {
    for (const file of [
      routePath,
      'apps/finance/src/app/api/v1/holdings/[holdingSlug]/pms/route.ts',
      'apps/pms/src/app/api/v1/holdings/[holdingSlug]/pms/route.ts',
    ])
      expect(existsSync(resolve(root, file)), file).toBe(true);
    for (const app of ['finance', 'pms'])
      expect(read(`apps/${app}/src/app/api/v1/holdings/[holdingSlug]/pms/route.ts`)).toContain(
        'export { GET, POST } from "@erpx/platform-workplace/routes/api/v1/holdings/[holdingSlug]/pms/route"',
      );
    // Exact native route is registered but fails closed until composition
    // opts in, and no gateway entry exists for the bare /pms path.
    const http = read('modules/pms/server/src/adapters/pms_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms"');
    expect(http).toContain('get(read_workspace).post(workspace_command)');
    expect(http).toContain('"PMS_WORKSPACE_UNAVAILABLE"');
    expect(http).toContain('"PMS_WORKSPACE_COMMAND_UNAVAILABLE"');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPrefixes: string[];
      holdingPaths: Array<{ method: string; path: string }>;
    };
    expect(gateway.holdingPaths.some((entry) => entry.path === 'pms')).toBe(false);
    expect(gateway.holdingPrefixes).not.toContain('pms');
    expect(gateway.holdingPrefixes).toContain('pms/reports');
  });

  it('GET list rooms/housekeeping delegates to the mounted native room-board route, fail-closed', () => {
    const source = route();
    expect(source).toContain('section === "rooms" || section === "housekeeping" || section === "front-desk"');
    expect(source).toContain('nativePmsRoomBoard(actor, holdingSlug, section, {');
    expect(source).toContain('if (!nativePmsAvailable())');
    expect(source).toContain('"NATIVE_PMS_UNAVAILABLE"');
    const http = read('modules/pms/server/src/adapters/pms_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/rooms", get(read_rooms)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/front-desk"');
    expect(http).toContain('get(read_front_desk)');
    expect(composition()).toContain('erpx_pms_server::public::pms_http::pms_http_router(pms_targets)');
    // The TS transport is retained only to call the native owner by config.
    expect(read('platform/workplace/src/lib/native-pms.ts')).toContain('process.env.ERPX_NATIVE_PMS_CONFIG');
    expect(read('platform/workplace/src/lib/native-pms.ts')).toContain('native.roomBoard(await headers(), page, input)');
  });

  it('GET non-list fallback stays on TS pmsWorkspace (blocker for deletion)', () => {
    const source = route();
    expect(source).toContain('data: await pmsWorkspace(');
    expect(source).toContain('pmsReadSelectionFromSearch(search)');
    expect(source).toContain('search.get("dayControls") === "1"');
    expect(read('modules/pms/server/src/adapters/pms.ts')).toContain(
      'export async function pmsWorkspace(actor: WorkContext, propertyId?: string, includeDayControls = false, frontMode = false, selection?: PmsReadSelection)',
    );
    expect(read('modules/pms/server/src/application/pms.ts')).toContain('async function pmsWorkspace(actor: WorkContext');
  });

  it('POST native guest-account branch is mounted and gated, with explicit TS exclusions', () => {
    const source = route();
    expect(source).toContain('operation !== "charge.import_pos"');
    expect(source).toContain('nativePmsGuestAccountOperations.has(operation)');
    expect(source).toContain('!hasAttachments');
    expect(source).toContain('!actor.departmentId');
    expect(source).toContain('!actor.beta');
    expect(source).toContain('nativePmsGuestAccountCommand(request, actor, holdingSlug, canonicalRecord, key)');
    expect(source).toContain('if (!nativePmsGuestAccountAvailable())');
    const command = read('modules/pms/ui/src/adapters/server/native-pms-command.ts');
    for (const op of ['guest_account.create', 'guest_account.update', 'charge.add', 'guest_account.transfer'])
      expect(command).toContain(`'${op}'`);
    expect(command).toContain('process.env.ERPX_NATIVE_PMS_CONFIG !== undefined');
    const http = read('modules/pms/server/src/adapters/guest_account_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/guest-account"');
    expect(http).toContain('post(command)');
    expect(composition()).toContain('erpx_pms_server::public::guest_account::pms_guest_account_router(');
  });

  it('POST stay.assign/stay.move is native-only via the mounted stay-room router, fail-closed (row 2)', () => {
    const source = route();
    // Explicit rejections preserve the TS errors; stay ops never fall through.
    expect(source).toContain('new Set(["stay.assign", "stay.move"])');
    expect(source).toContain('nativePmsStayRoomOperations.has(operation) && hasAttachments');
    expect(source).toContain('nativePmsStayRoomOperations.has(operation) && (actor.departmentId || actor.beta)');
    expect(source).toContain('nativePmsStayRoomBody(canonicalRecord, operation)');
    expect(source).toContain('stayId: input.id');
    expect(source).toContain('"PMS_PROPERTY_REQUIRED"');
    expect(source).toContain('"PMS_STAY_ROOM_REQUEST_INVALID"');
    expect(source).toContain('if (!nativePmsStayRoomAvailable())');
    expect(source).toContain('"The native Hotel stay service is unavailable."');
    expect(source).toContain('nativePmsStayRoomCommand(request, actor, holdingSlug, stayBody, key)');
    expect(source).toContain('/pms/stay-room');
    expect(source).toContain('nativePmsConfiguration(raw)');
    // The stay branch returns before the TS pmsCommand fallback.
    expect(source.indexOf('nativePmsStayRoomCommand(request, actor, holdingSlug, stayBody, key)')).toBeLessThan(
      source.indexOf('pmsCommand(write, actor, body, key)'),
    );
    const http = read('modules/pms/server/src/adapters/stay_room_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/stay-room"');
    expect(http).toContain('post(command)');
    expect(composition()).toContain('erpx_pms_server::public::stay_room::pms_stay_room_router(pms_stay_room_targets)');
    // Rust domain mirrors the retained engine lifecycle errors.
    const domain = read('modules/pms/server/src/domain/stay_room.rs');
    expect(domain).toContain('"PMS_STAY_ROOM_REQUEST_INVALID"');
    expect(domain).toContain('"PMS_STAY_CLOSED"');
    expect(domain).toContain('"PMS_DEPARTURE_DUE"');
  });

  it('POST 12 room-command ops are native-only via the mounted room-command router, fail-closed (row 3; task.complete split is row 6)', () => {
    const source = route();
    // Explicit rejections preserve the TS errors; the 12 ops never fall through.
    expect(source).toContain('const nativePmsRoomCommandOperations = new Set([');
    for (const op of [
      'room_type.save',
      'room.save',
      'room.dnd',
      'room.observe',
      'task.create',
      'task.assign',
      'task.start',
      'task.inspect',
      'maintenance.open',
      'maintenance.close',
      'block.create',
      'block.release',
    ])
      expect(source).toContain(`"${op}"`);
    // task.complete (the 13th family op) is pinned separately in row 6:
    // attachment-free it is native-only, with attachments it stays on TS
    // for binding, which the Rust room-command transport cannot carry.
    expect(source).toContain('nativePmsRoomCommandOperations.has(operation) && hasAttachments && operation !== "task.complete"');
    expect(source).toContain('nativePmsRoomCommandOperations.has(operation) && (actor.departmentId || actor.beta)');
    expect(source).toContain('"PMS_ATTACHMENT_ACTION"');
    expect(source).toContain('"PMS_BRANCH_REQUIRED"');
    expect(source).toContain('nativePmsRoomCommandBody(canonicalRecord, operation)');
    expect(source).toContain('"PMS_PROPERTY_REQUIRED"');
    expect(source).toContain('"PMS_ROOM_COMMAND_REQUEST_INVALID"');
    expect(source).toContain('roomId: id(input.roomId)');
    expect(source).toContain('...target("taskId")');
    expect(source).toContain('...target("blockId")');
    expect(source).toContain('if (!nativePmsRoomCommandAvailable())');
    expect(source).toContain('"The native Hotel room service is unavailable."');
    expect(source).toContain('nativePmsRoomCommand(request, actor, holdingSlug, roomBody, key)');
    expect(source).toContain('/pms/room-command');
    expect(source).toContain('nativePmsConfiguration(raw)');
    // The room-command branch returns before the TS pmsCommand fallback.
    expect(source.indexOf('nativePmsRoomCommand(request, actor, holdingSlug, roomBody, key)')).toBeLessThan(
      source.indexOf('pmsCommand(write, actor, body, key)'),
    );
    const http = read('modules/pms/server/src/adapters/room_command_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/room-command"');
    expect(http).toContain('post(command)');
    expect(composition()).toContain('erpx_pms_server::public::room_command::pms_room_command_router(');
    // Rust domain mirrors the retained engine lifecycle errors and ops.
    const domain = read('modules/pms/server/src/domain/room_command.rs');
    expect(domain).toContain('"PMS_ROOM_COMMAND_REQUEST_INVALID"');
    for (const op of ['room_type.save', 'room.dnd', 'task.start', 'maintenance.open', 'block.release'])
      expect(domain).toContain(`"${op}" => Some(Self::`);
  });

  it('POST reservation.cancel is native-only via the mounted reservation router, fail-closed (row 4)', () => {
    const source = route();
    // Explicit rejections preserve the TS errors; reservation.cancel never
    // falls through to TS.
    expect(source).toContain('new Set(["reservation.cancel", "reservation.change"])');
    expect(source).toContain('nativePmsReservationOperations.has(operation) && hasAttachments');
    expect(source).toContain('nativePmsReservationOperations.has(operation) && (actor.departmentId || actor.beta)');
    expect(source).toContain('"PMS_ATTACHMENT_ACTION"');
    expect(source).toContain('"PMS_BRANCH_REQUIRED"');
    expect(source).toContain('nativePmsReservationBody(canonicalRecord, operation)');
    expect(source).toContain('reservationId: input.id');
    expect(source).toContain('fee: fee ?? 0');
    expect(source).toContain('"PMS_PROPERTY_REQUIRED"');
    expect(source).toContain('"PMS_RESERVATION_REQUEST_INVALID"');
    expect(source).toContain('if (!nativePmsReservationAvailable())');
    expect(source).toContain('"The native Hotel reservation service is unavailable."');
    expect(source).toContain('nativePmsReservationCommand(request, actor, holdingSlug, reservationBody, key)');
    expect(source).toContain('/pms/reservation');
    expect(source).toContain('nativePmsConfiguration(raw)');
    // Reservation creation stays on TS: its currency, campaign and
    // quote/payment-pending pre-checks have no Rust equivalents yet.
    expect(source).not.toContain('"reservation.create"');
    // The reservation-cancel branch returns before the TS pmsCommand fallback.
    expect(source.indexOf('nativePmsReservationCommand(request, actor, holdingSlug, reservationBody, key)')).toBeLessThan(
      source.indexOf('pmsCommand(write, actor, body, key)'),
    );
    const http = read('modules/pms/server/src/adapters/reservation_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/reservation"');
    expect(http).toContain('post(command)');
    expect(composition()).toContain('erpx_pms_server::public::reservation::pms_reservation_router(');
    // Rust domain mirrors the retained engine lifecycle errors; a nonzero
    // fee is refused explicitly because the owner command never posts a fee.
    const domain = read('modules/pms/server/src/domain/reservation.rs');
    expect(domain).toContain('"PMS_RESERVATION_REQUEST_INVALID"');
    expect(domain).toContain('"PMS_RESERVATION_CLOSED"');
    expect(domain).toContain('"PMS_ALREADY_CHECKED_IN"');
    expect(domain).toContain('"PMS_FEE_ACCOUNT_REQUIRED"');
    expect(domain).toContain('"reservation.cancel" => Some(Self::Cancel)');
  });

  it('POST reservation.change is native-only via the mounted reservation router, fail-closed (row 5)', () => {
    const source = route();
    // The TS engine has no reservation.change case (404 PMS_UNKNOWN_OPERATION)
    // and no TS producer sends it; native routing is the S1-style capability
    // addition for guest_account.update/adjustment, not a parity move.
    expect(read('modules/pms/ui/src/lib/pms-engine.ts')).not.toContain('"reservation.change"');
    expect(read('modules/pms/ui/src/lib/pms-engine.ts')).toContain('"PMS_UNKNOWN_OPERATION"');
    // Same explicit rejections and fail-closed gate as reservation.cancel;
    // the change body builder maps the bounded input onto the Rust transport.
    expect(source).toContain('operation === "reservation.change"');
    expect(source).toContain('reservationId: input.id');
    expect(source).toContain('rooms: (input.rooms as unknown[]).map(line)');
    expect(source).toContain('childAges: (room.childAges as number[] | undefined) ?? []');
    expect(source).toContain('quantity: (room.quantity as number | undefined) ?? 1');
    expect(source).toContain('nativePmsReservationOperations.has(operation) && hasAttachments');
    expect(source).toContain('nativePmsReservationOperations.has(operation) && (actor.departmentId || actor.beta)');
    expect(source).toContain('if (!nativePmsReservationAvailable())');
    expect(source).toContain('"The native Hotel reservation service is unavailable."');
    // The reservation branch returns before the TS pmsCommand fallback.
    expect(source.indexOf('nativePmsReservationCommand(request, actor, holdingSlug, reservationBody, key)')).toBeLessThan(
      source.indexOf('pmsCommand(write, actor, body, key)'),
    );
    // Rust proof: domain parses Change, the HTTP transport decodes only the
    // bounded change fields, and composition mounts the same reservation
    // router already proven for cancel. Creation stays TS (row 6 notes).
    const http = read('modules/pms/server/src/adapters/reservation_http.rs');
    expect(http).toContain('PmsReservationOperation::Change');
    expect(http).toContain('PmsReservationCommandInput::Change');
    expect(composition()).toContain('erpx_pms_server::public::reservation::pms_reservation_router(');
    const domain = read('modules/pms/server/src/domain/reservation.rs');
    expect(domain).toContain('"reservation.change" => Some(Self::Change)');
    expect(domain).toContain('"PMS_CONTACT_HOTEL"');
    expect(domain).toContain('"PMS_ALREADY_CHECKED_IN"');
    expect(source).not.toContain('"reservation.create"');
  });

  it('POST task.complete without attachments is native-only via the mounted room-command router, fail-closed; with attachments it stays on TS for binding (row 6)', () => {
    const source = route();
    expect(source).toContain('"task.complete"');
    // Shares the task.start body-builder case: taskId target, checked, notes.
    expect(source).toContain('case "task.start":');
    expect(source).toContain('case "task.complete": {');
    // Attachment-bearing task.complete is not rejected with the room-command
    // 422 and does not enter native dispatch; it falls through to the TS
    // pmsCommand fallback below, where attachment binding lives.
    expect(source).toContain(
      'nativePmsRoomCommandOperations.has(operation) && hasAttachments && operation !== "task.complete"',
    );
    expect(source).toContain('(operation !== "task.complete" || hasAttachments === false)');
    expect(source.indexOf('(operation !== "task.complete" || hasAttachments === false)')).toBeLessThan(
      source.indexOf('pmsCommand(write, actor, body, key)'),
    );
    // Department/beta actors are still rejected explicitly before dispatch
    // (including the attachment-bearing case, matching TS check order).
    expect(source).toContain('nativePmsRoomCommandOperations.has(operation) && (actor.departmentId || actor.beta)');
    expect(source).toContain('"PMS_BRANCH_REQUIRED"');
    expect(source).toContain('if (!nativePmsRoomCommandAvailable())');
    expect(source).toContain('"The native Hotel room service is unavailable."');
    expect(source).toContain('nativePmsRoomCommand(request, actor, holdingSlug, roomBody, key)');
    expect(source).toContain('/pms/room-command');
    // TS retention reason: task.complete is one of only three ops allowed
    // attachment binding, with a pms_task/pms_task_completion descriptor.
    const application = read('modules/pms/server/src/application/pms.ts');
    expect(application).toContain('!["task.complete", "lost.release", "ota.settle"].includes(op)');
    expect(application).toContain('targetType: "pms_task"');
    expect(application).toContain('bindingType: "pms_task_completion"');
    // TS engine shares one case for task.start/task.complete (checked/notes).
    const engine = read('modules/pms/ui/src/lib/pms-engine.ts');
    expect(engine).toContain('case "task.start":');
    expect(engine).toContain('case "task.complete": {');
    // Rust proof: same mounted router as row 3, TaskProgress transport for
    // both ops, domain parses task.complete to the pms.housekeeping
    // permission and mirrors the shared progress errors exactly.
    const http = read('modules/pms/server/src/adapters/room_command_http.rs');
    expect(http).toContain('PmsRoomCommandOperation::TaskStart | PmsRoomCommandOperation::TaskComplete');
    expect(http).toContain('PmsRoomCommandInput::TaskComplete');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/room-command"');
    expect(http).toContain('post(command)');
    expect(composition()).toContain('erpx_pms_server::public::room_command::pms_room_command_router(');
    const domain = read('modules/pms/server/src/domain/room_command.rs');
    expect(domain).toContain('"task.complete" => Some(Self::TaskComplete)');
    expect(domain).toContain('Self::TaskComplete =>');
    expect(domain).toContain('"PMS_CHECKLIST_REQUIRED"');
    expect(domain).toContain('"PMS_CLEANING_STALE"');
    expect(domain).toContain('"PMS_TASK_ASSIGNMENT"');
    expect(domain).toContain('"PMS_DND"');
    // reservation.create stays TS: TS-only currency/FX/campaign pre-checks
    // have no Rust reservation equivalent (grep proof in row 6 report).
    expect(source).not.toContain('"reservation.create"');
  });

  it('POST fallback stays on TS pmsCommand for ops outside the native guest-account, stay-room, room-command and reservation sets', () => {
    const source = route();
    expect(source).toContain('data: await measureReadPhase("pms_command", () => pmsCommand(write, actor, body, key))');
    // charge.import_pos, attachment-bearing, and department/beta guest-account,
    // stay-room, room-command and reservation ops are rejected or handled
    // natively above; only ops outside all four native sets (incl.
    // reservation creation) plus attachment-bearing task.complete, which
    // stays on TS for attachment binding (row 6), reach this.
    expect(source).not.toContain('charge.import_pos stays on');
    const application = read('modules/pms/server/src/application/pms.ts');
    expect(application).toContain('if (op === "charge.import_pos")');
    expect(application).toContain('"PMS_INTERNAL_COMMAND"');
    expect(application).toContain("'refund.request', 'refund.approve', 'refund.reject', 'refund.pay'");
    expect(application).toContain('op === "booking.save" && s.property.config.booking?.published');
    expect(read('modules/pms/server/src/adapters/pms.ts')).toContain(
      'export function pmsCommand(db: TransactionalSqlDatabase, actor: WorkContext, raw: unknown, key: string, worker = false)',
    );
  });

  it('row 7 pin: reservation.create is flipped on the bare Rust dispatch; night mounted in composition; GET workspace stays blocked', () => {
    const source = route();
    // reservation.create: the TS route branch is still absent (browser
    // traffic stays on the TS fallthrough until the W1 gateway entry),
    // but the Rust port is complete and the bare-path composition
    // dispatch now owns the operation:
    // - application guards currency mismatch / non-USD FX / campaign
    //   (`create_pre_plan_guards`, formerly TS-only);
    // - domain quote-mismatch PMS_QUOTE_CHANGED, payment_pending state
    //   and bookingPolicy from the computed quote;
    // - HTTP transport carries quote/paymentPending/currency fields.
    expect(source).not.toContain('"reservation.create"');
    const application = read('modules/pms/server/src/application/pms.ts');
    for (const code of ['PMS_CURRENCY_SETUP_REQUIRED', 'MANUAL_RATE_REQUIRED', 'PMS_CAMPAIGN_UNKNOWN'])
      expect(application).toContain(code);
    const engine = read('modules/pms/ui/src/lib/pms-engine.ts');
    expect(engine).toContain('"PMS_QUOTE_CHANGED"');
    expect(engine).toContain('bookingPolicy: quoted.policy');
    expect(application).toContain('if (op === \'reservation.create\'');
    const guards = read('modules/pms/server/src/application/reservation.rs');
    expect(guards).toContain('create_pre_plan_guards');
    for (const code of ['PMS_CURRENCY_SETUP_REQUIRED', 'MANUAL_RATE_REQUIRED', 'PMS_CAMPAIGN_UNKNOWN'])
      expect(guards, code).toContain(code);
    const domain = read('modules/pms/server/src/domain/reservation.rs');
    for (const token of ['PMS_QUOTE_CHANGED', 'payment_pending', 'bookingPolicy'])
      expect(domain, token).toContain(token);
    const http = read('modules/pms/server/src/adapters/reservation_http.rs');
    expect(http).toContain('PmsReservationOperation::Create');
    for (const token of ['payment_pending', 'currency'])
      expect(http, token).toContain(token);
    // Bare-path flip: composition dispatches reservation.create to the
    // staff reservation port; every other op keeps the fail-closed code.
    const pms = read('platform/composition/src/pms.rs');
    expect(pms).toContain('fn workspace_command');
    expect(pms).toContain('"reservation.create"');
    expect(pms).toContain('workspace_reservation_create');
    expect(pms).toContain('"PMS_WORKSPACE_COMMAND_UNAVAILABLE"');
    // night.start/resume/step: domain parses the ops, the HTTP adapter
    // and the composition backend exist, and the router is mounted in
    // composition (native_lane_mounts.rs, W5) behind the gateway path.
    const nightDomain = read('modules/pms/server/src/domain/night_audit.rs');
    expect(nightDomain).toContain('"night.start" => Some(Self::Start)');
    expect(nightDomain).toContain('"night.resume" => Some(Self::Resume)');
    expect(existsSync(resolve(root, 'modules/pms/server/src/adapters/night_audit_http.rs'))).toBe(true);
    expect(pms).toContain('PmsNightAuditHttpBackend');
    expect(read('platform/composition/src/native_lane_mounts.rs')).toContain('pms_night_audit_router');
    expect(composition()).not.toContain('night_audit');
    // GET workspace: transport exists in pms_http.rs but composition
    // provides no workspace override, so the trait default still fails
    // closed (PMS_WORKSPACE_UNAVAILABLE, pinned in the first test).
    expect(pms).not.toContain('fn workspace<');
    expect(pms).not.toContain('fn workspace(');
  });

  it('row 8 pin: refreshed census — reservation.create flipped on bare dispatch; no other remaining safe native-only op (Rust grep proof)', () => {
    const source = route();
    // No new dispatch exists in the retained TS workspace route. The
    // bare Rust dispatch now owns reservation.create (below); the
    // remaining mounted-Rust candidates stay blocked, and every other
    // TS fallback op has no Rust operation equivalent.
    for (const op of ['"reservation.create"', '"night.start"', '"night.resume"', '"night.step"'])
      expect(source, op).not.toContain(op);
    // Remaining-op census (representative per family: stay lifecycle,
    // cashier/refund, payment, setup, housekeeping, accounting, shift,
    // credit, booking, guest accounts): none of these TS engine/application
    // operation strings appears in any Rust domain/adapter source. The
    // already-flipped sets (guest-account, stay-room, room-command,
    // reservation cancel/change) are excluded.
    const rustCorpus = (dir: string): string =>
      readdirSync(resolve(root, dir), { withFileTypes: true })
        .flatMap((entry) =>
          entry.isDirectory()
            ? [rustCorpus(`${dir}/${entry.name}`)]
            : entry.name.endsWith('.rs')
              ? [read(`${dir}/${entry.name}`)]
              : [],
        )
        .join('\n');
    const rust =
      rustCorpus('modules/pms/server/src/domain') + rustCorpus('modules/pms/server/src/adapters');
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
      expect(rust, op).not.toContain(`"${op}"`);
    // reservation.create: flipped on the bare Rust dispatch (row 7
    // proof: application pre-plan guards, domain quote/payment-pending/
    // bookingPolicy, transport quote/paymentPending/currency fields);
    // the TS route branch stays absent until the W1 gateway entry.
    expect(read('modules/pms/server/src/adapters/reservation_http.rs')).toContain(
      'PmsReservationOperation::Create',
    );
    expect(read('modules/pms/server/src/application/reservation.rs')).toContain('create_pre_plan_guards');
    expect(read('platform/composition/src/pms.rs')).toContain('workspace_reservation_create');
    // night.*: domain/app/postgres ports, HTTP adapter and composition
    // backend exist, and the router is mounted in composition
    // (native_lane_mounts.rs, W5); the bare workspace_command dispatch
    // owns only reservation.create, so night ops fail closed there.
    expect(existsSync(resolve(root, 'modules/pms/server/src/adapters/night_audit_http.rs'))).toBe(true);
    expect(read('platform/composition/src/pms.rs')).toContain('PmsNightAuditHttpBackend');
    expect(read('platform/composition/src/native_lane_mounts.rs')).toContain('pms_night_audit_router');
    expect(composition()).not.toContain('night_audit');
    const http = read('modules/pms/server/src/adapters/pms_http.rs');
    expect(http).toContain('"PMS_WORKSPACE_UNAVAILABLE"');
    expect(http).toContain('"PMS_WORKSPACE_COMMAND_UNAVAILABLE"');
    // Default GET workspace: composition provides no workspace override
    // behind the mounted bare-path transport, so every non-native
    // selection (dashboard/setup/report/choices/calendar/detail and the
    // other list sections) stays on TS pmsWorkspace.
    expect(read('platform/composition/src/pms.rs')).not.toContain('fn workspace<');
    expect(read('platform/composition/src/pms.rs')).not.toContain('fn workspace(');
    expect(read('platform/composition/src/pms.rs')).toContain('fn workspace_command');
    // task.complete with attachments: the Rust room-command transport
    // carries no attachment fields, so attachment binding stays on TS
    // (row 6); there is no attachment-safe native flip for that class.
    for (const file of [
      'modules/pms/server/src/adapters/room_command_http.rs',
      'modules/pms/server/src/domain/room_command.rs',
    ])
      expect(read(file), file).not.toContain('attachment');
    // charge.import_pos stays an explicit internal-only rejection before
    // the native guest-account call, never a browser-native flip.
    expect(source.indexOf('operation === "charge.import_pos"')).toBeLessThan(
      source.indexOf('nativePmsGuestAccountCommand(request, actor, holdingSlug, canonicalRecord, key)'),
    );
  });

  it('row 9 pin: refreshed full census — reservation.create flipped on bare dispatch; no other remaining safe native-only op (Rust grep proof)', () => {
    const source = route();
    // No new dispatch exists in the retained TS workspace route. The
    // bare Rust dispatch now owns reservation.create (below); night.*
    // is mounted in composition, and every other remaining TS fallback op has no
    // Rust operation equivalent.
    for (const op of ['"reservation.create"', '"night.start"', '"night.resume"', '"night.step"'])
      expect(source, op).not.toContain(op);
    // Full remaining-op census: every TS engine/application op not already
    // flipped (guest-account, stay-room, room-command incl. attachment-free
    // task.complete, reservation cancel/change). Excluded, with reasons
    // pinned below: payment.unallocated and stay.route_guest_account (only
    // non-command Rust hits), night.* and reservation.create (mounted or
    // parsed in Rust but blocked below).
    const rustCorpus = (dir: string): string =>
      readdirSync(resolve(root, dir), { withFileTypes: true })
        .flatMap((entry) =>
          entry.isDirectory()
            ? [rustCorpus(`${dir}/${entry.name}`)]
            : entry.name.endsWith('.rs')
              ? [read(`${dir}/${entry.name}`)]
              : [],
        )
        .join('\n');
    const rust =
      rustCorpus('modules/pms/server/src/domain') + rustCorpus('modules/pms/server/src/adapters');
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
    ]) {
      expect(rust, op).not.toContain(`"${op}"`);
      expect(source, op).not.toContain(`"${op}"`);
    }
    // The two excluded census strings exist in Rust only in non-command
    // contexts: a ledger entry description in the refund/stripe domain and
    // a canonicalisation replace in native_lane_19, neither a mounted
    // command parse for the bare workspace POST.
    expect(read('modules/pms/server/src/domain/refund.rs')).toContain('"payment.unallocated"');
    expect(read('modules/pms/server/src/adapters/native_lane_19/domain.rs')).toContain(
      'value.replace("stay.route_folio", "stay.route_guest_account")',
    );
    // reservation.create: flipped on the bare Rust dispatch. The Rust
    // port carries the full TS guard set (currency mismatch, missing FX
    // rate, unknown campaign, stale quote, quoted policy/state); the TS
    // route branch stays absent until the W1 gateway entry.
    expect(read('modules/pms/server/src/adapters/reservation_http.rs')).toContain(
      'PmsReservationOperation::Create',
    );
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
    for (const token of ['payment_pending', 'currency'])
      expect(reservationHttp, token).toContain(token);
    const pmsComposition = read('platform/composition/src/pms.rs');
    expect(pmsComposition).toContain('fn workspace_command');
    expect(pmsComposition).toContain('"reservation.create"');
    expect(pmsComposition).toContain('workspace_reservation_create');
    // night.start/resume/step: domain parses all three, the HTTP adapter
    // and composition backend exist, but the router is not mounted in
    // composition (W5), so the bare dispatch does not reach it today.
    const nightDomain = read('modules/pms/server/src/domain/night_audit.rs');
    expect(nightDomain).toContain('"night.start" => Some(Self::Start)');
    expect(nightDomain).toContain('"night.resume" => Some(Self::Resume)');
    expect(nightDomain).toContain('"night.step" => Some(Self::Step)');
    expect(existsSync(resolve(root, 'modules/pms/server/src/adapters/night_audit_http.rs'))).toBe(true);
    expect(read('platform/composition/src/pms.rs')).toContain('PmsNightAuditHttpBackend');
    expect(read('platform/composition/src/native_lane_mounts.rs')).toContain('pms_night_audit_router');
    expect(composition()).not.toContain('night_audit');
    // GET workspace: transport exists in pms_http.rs but composition
    // provides no workspace override, so the trait default still fails
    // closed. Bare POST dispatch exists for reservation.create only;
    // every other op keeps the fail-closed trait-default code.
    const http = read('modules/pms/server/src/adapters/pms_http.rs');
    expect(http).toContain('"PMS_WORKSPACE_UNAVAILABLE"');
    expect(http).toContain('"PMS_WORKSPACE_COMMAND_UNAVAILABLE"');
    expect(read('platform/composition/src/pms.rs')).not.toContain('fn workspace<');
    expect(read('platform/composition/src/pms.rs')).not.toContain('fn workspace(');
    expect(read('platform/composition/src/pms.rs')).toContain('fn workspace_command');
    // task.complete with attachments: TS binds inside the same transaction
    // against the pre-command task version, which a split native
    // room-command call (already version-bumped) plus a separate bind
    // cannot reproduce; the Rust room-command transport has no attachment
    // fields. Attachment binding stays on TS (row 6).
    expect(application).toContain('expectedTargetVersion: targetRecord?.version');
    expect(application).toContain('bindingType: "pms_task_completion"');
    for (const file of [
      'modules/pms/server/src/adapters/room_command_http.rs',
      'modules/pms/server/src/domain/room_command.rs',
    ])
      expect(read(file), file).not.toContain('attachment');
    // charge.import_pos stays an explicit internal-only rejection before
    // the native guest-account call, never a browser-native flip.
    expect(source.indexOf('operation === "charge.import_pos"')).toBeLessThan(
      source.indexOf('nativePmsGuestAccountCommand(request, actor, holdingSlug, canonicalRecord, key)'),
    );
  });

  it('census only: public-booking producers and refund() are separate native subpaths, not this route', () => {
    const source = route();
    expect(source).not.toContain('public-booking');
    expect(source).not.toContain('booking-refunds');
    const http = read('modules/pms/server/src/adapters/pms_http.rs');
    for (const sub of ['public-booking/quote', 'public-booking/offers', 'public-booking/reservations', 'booking-refunds'])
      expect(http).toContain(`/pms/${sub}`);
    // Trait defaults fail closed until composition opts in.
    expect(http).toContain('"PMS_REFUND_UNAVAILABLE"');
    expect(http).toContain('"PMS_PUBLIC_QUOTE_UNAVAILABLE"');
    // Booking-mail producer flag stays lead-owned composition config.
    const pms = read('platform/composition/src/pms.rs');
    expect(pms).toContain('pub fn booking_mail_config(origin: String)');
    expect(pms).toContain('std::env::var("BETTER_AUTH_SECRET")');
    expect(pms).toContain('std::env::var("RESEND_FROM")');
    expect(pms).toContain('fn refund<');
  });
});
