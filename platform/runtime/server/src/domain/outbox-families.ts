/**
 * Exact complement of the native projection supervisor's claim predicate.
 *
 * Keep this list in lockstep with `PMS_SOCIAL_EVENTS` in
 * `modules/workflow/server/src/domain/pms_social_event.rs` and with
 * `projection_owned_predicate` in
 * `platform/runtime/server/src/domain/outbox_families.rs`. The retained
 * TypeScript `runOne` loop excludes these families so both supervisors can
 * never claim the same durable event.
 */
export const pmsSocialEvents = [
  'pms.reservation.create',
  'pms.reservation.cancel',
  'pms.stay.check_in',
  'pms.stay.check_out',
  'pms.task.complete',
  'pms.task.inspect',
  'pms.payment.request_transfer',
  'pms.payment.verify_transfer',
  'pms.payment.cancel_transfer',
  'pms.charge.correction.request',
  'pms.charge.correction.review',
  'pms.refund.request',
  'pms.refund.approve',
  'pms.refund.reject',
  'pms.refund.pay',
  'pms.shift.close',
  'pms.shift.review',
  'pms.night.step',
] as const;

const labels = pmsSocialEvents.map(event => `'${event}'`).join(',');

export const nativeProjectionPredicate =
  `(e.event_type LIKE 'task.%' OR e.event_type = 'routine.run'` +
  ` OR (e.event_type LIKE 'leave.%' AND e.event_type NOT LIKE 'leave.policy.%')` +
  ` OR (e.event_type LIKE 'overtime.%' AND e.event_type <> 'overtime.eligibility')` +
  ` OR e.event_type LIKE 'people.payroll.%'` +
  ` OR e.event_type IN (${labels})` +
  ` OR e.event_type IN ('commerce.customer-notification.queue','commerce.customer-notification.retry','commerce.customer-notification.reconcile','request.ai.prepare'))`;
