import { cancellationEligibility, localDeadline } from "@erpx/pms-server/public/rules/pms-booking";
import {
  bookingPaymentStatus,
  manageBooking,
  nativePublicCatalogCommand,
  type BookingCatalogHotel,
  bookingSnapshot,
  queueMail,
  bookingSummary,
  deliverBookingEmails,
  bookingRateLimit,
  requestBookingRefund,
} from "@erpx/pms-server/public/pms-booking";
import {guestBookingDocument} from "@erpx/pms-server/public/pms/guest-document";
import {staffBookingChange} from "@erpx/pms-server/public/pms/staff-booking-changes";
import { publicChangeQuote, confirmBookingChange } from "@erpx/pms-server/public/pms-booking-changes";
import { createHmac } from "node:crypto";
import {drainPos,verifyPosStripeSignature} from '@erpx/pos-server/public/pos-stripe';
import {enqueue} from "@erpx/pos-server/public/pos-core";
import {pmsFinanceOverview} from "@erpx/pms-server/public/pms/finance";
import {createPmsStripePayment,pmsStripePaymentStatus,reconcilePmsStripePayment,requestPmsStripeRefund,processPmsStripeRefund,recoverPmsStripeRefund} from "@erpx/pms-server/public/pms-stripe";
import { packageGrantStore, readCompanyPackageGrants, packageGrantRevision } from "@erpx/commercial-server/public/package-grants";
import { withOwnerPackageObligations, readOwnerPackageObligations, ownerPackageObligations } from "@erpx/commercial-server/public/owner-package-obligations";
import { publicBookingDirectory } from "@erpx/pms-server/public/public-booking-directory";
import { activeHoldingBindings } from "@erpx/platform-runtime-server/public/runtime";
import { beforeAll, beforeEach, afterEach, expect, it, vi } from "vitest";
import { applyMigrations, env } from "../../support/runtime-env";
import { seedExpenseCompany } from "../../../fixtures/expenses/company";
import { pmsCommand, loadPms } from "../../../modules/pms/server/src/public/pms";
import { records, record, pmsAccountKeys, type Config } from "@erpx/pms-server/public/rules/pms";
import { availability } from "@erpx/pms-ui/lib/pms-engine";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { readBoundedPublicBookingBody } from "@erpx/pms-server/public/public-booking-body";

vi.mock("@erpx/platform-runtime-server/adapters/runtime", async () => {
  const { env } = await import("../../support/runtime-env");
  return { holdingResources: async (id:string) => ({ write: id==="h002"?env.H002_DB:env.H001_DB }), holdingBindingBySlug:async(slug:string)=>({id:slug==="other-tenant"?"h002":"h001",slug}), activeHoldingBindings:vi.fn(async()=>[]),runtimeEnv:async()=>({CONTROL_DB:env.CONTROL_DB,ERPX_ENVIRONMENT:"local",BETTER_AUTH_SECRET:"test-booking-secret-32-characters-long",ERPX_PUBLIC_ORIGIN:"https://hotel.example.test",RESEND_API_KEY:"test-key",RESEND_FROM:"hotel@example.test",ERPX_RESOURCE_SLOTS:JSON.stringify([{id:'h001',write:'H001_DB',read:'H001_READ_DB',files:'H001_FILES'},{id:'h002',write:'H002_DB',read:'H002_READ_DB',files:'H002_FILES',beta:true},{id:'h003',write:'H003_DB',read:'H003_READ_DB',files:'H003_FILES',internal:true}])}) };
});
const catalog = async (): Promise<BookingCatalogHotel[]> =>
  (await nativePublicCatalogCommand(new Headers(), "acme")) as unknown as BookingCatalogHotel[];
const db = env.H001_DB,
  key = () => crypto.randomUUID();
let f: Awaited<ReturnType<typeof seedExpenseCompany>>,
  owner: WorkContext,
  reviewer: WorkContext,
  operationalReviewer: WorkContext,
  propertyId: string,
  typeId: string,
  rateId: string,
  roomId: string,
  guestId: string,
  accounts: Config["accounts"];
beforeAll(async () => {
  await applyMigrations(db, env.STAFF_TEST_MIGRATIONS);
  await applyMigrations(env.CONTROL_DB,env.CONTROL_TEST_MIGRATIONS);
});
async function snapshot() {
  return loadPms(db, owner, propertyId);
}
async function cmd(operation: string, input: unknown = {}, actor = owner) {
  const s = await snapshot();
  return pmsCommand(
    db,
    actor,
    { propertyId, expectedVersion: s.property.version, operation, input },
    key(),
  );
}
beforeEach(async () => {
  vi.stubEnv('PMS_STRIPE_BOOKING_ENABLED','false');
  f = await seedExpenseCompany(db, env.H001_FILES);
  await db.prepare('DELETE FROM pms_booking_payments').run();
  await db.prepare('DELETE FROM pos_connections WHERE company_id=?').bind(f.company).run();
  await db.prepare("DELETE FROM pos_connections WHERE account_id='acct_hotel'").run();
  owner = f.owner;
  reviewer = await f.member("hotel-reviewer", "finance_approver");
  operationalReviewer = await f.member("hotel-manager", "pms_manager");
  propertyId = (
    await pmsCommand(
      db,
      owner,
      {
        operation: "property.create",
        input: {
          name: "Test Hotel",
          branchId: f.branch,
          businessDate: "2026-09-01",
        },
      },
      key(),
    )
  ).id;
  accounts = {} as Config["accounts"];
  for (const [i, k] of pmsAccountKeys.entries()) {
    const id = key();
    accounts[k] = id;
    const category = ["revenue", "service"].includes(k)
      ? "revenue"
      : ["advance", "deposit", "tax"].includes(k)
        ? "liability"
        : ["consumption", "commission", "cashDifference"].includes(k)
          ? "expense"
          : "asset";
    await db
      .prepare(
        "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES(?,?,?,?,?,?,'THB',1,1)",
      )
      .bind(id, f.chart, f.company, `PMS-${i}`, k, category)
      .run();
  }
  await cmd("accounting.save", {
    chartId: f.chart,
    accounts,
    taxBps: 700,
    serviceBps: 0,
    taxInclusive: false,
    advanceTax: true,
  });
  await cmd("accounting.approve", {}, reviewer);
  const liabilities=[key(),key()];
  for(const [i,id] of liabilities.entries())await db.prepare("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES(?,?,?,?,?,'liability','THB',1,1)").bind(id,f.chart,f.company,`ONLINE-${i}`,`Online liability ${i}`).run();
  await cmd("online_accounting.prepare",{refundPayable:liabilities[0],unallocated:liabilities[1]});
  await cmd("online_accounting.approve",{},reviewer);
  typeId = (
    await cmd("room_type.save", {
      name: "Deluxe",
      capacity: 2,
      amenities: "Shower",
    })
  ).id;
  roomId = (await cmd("room.save", { number: "101", typeId, active: true })).id;
  rateId = (
    await cmd("rate.save", {
      name: "Flexible",
      typeId,
      from: "2026-09-01",
      to: "2026-12-31",
      price: 10000,
    })
  ).id;
  await cmd("property.enable");
  vi.stubEnv("RESEND_API_KEY", "booking-test-key");
  vi.stubEnv("RESEND_FROM", "Hotel <hotel@example.test>");
  await cmd("booking.save", settings());
  guestId = (await cmd("guest.save", { name: "Test Guest" })).id;
});
afterEach(()=>{vi.useRealTimers();vi.unstubAllGlobals();vi.unstubAllEnvs();});

const now = Date.parse("2026-09-01T00:00:00Z");
const delivery = {
  secret: "test-booking-secret-32-characters-long",
  origin: "https://hotel.example.test",
  apiKey: "test-key",
  from: "hotel@example.test",
};
function settings(published = true) {
  return {
    published,
    description: "A quiet hotel",
    address: "Bangkok",
    contactEmail: "hotel@example.test",
    contactPhone: "0123456789",
    cancellationDays: 1,
    cancellationTime: "18:00",
    rateIds: [rateId],
    roomContent: [{ typeId, description: "A spacious room" }],
  };
}
function selection(extra: Record<string, unknown> = {}) {
  return {
    typeId,
    rateId,
    arrival: "2026-09-05",
    departure: "2026-09-07",
    adults: 2,
    quantity: 1,
    childAges: [],
    ...extra,
  };
}
async function bookPublic(extra: Record<string, unknown> = {}) {
  await cmd("guest.save", { id: guestId, name: "Online Guest", email: "guest@example.test" });
  const id = (await cmd("reservation.create", { guestId, source: "website", rooms: [selection(extra)] })).id;
  const s = await snapshot();
  await queueMail(db, s, id, "acme", "confirmation", delivery, now);
  return bookingSummary(s, id, now);
}
async function token(id: string) {
  const row = await db
    .prepare(
      "SELECT id FROM pms_booking_tokens WHERE reservation_id=? ORDER BY created_at DESC LIMIT 1",
    )
    .bind(id)
    .first<{ id: string }>();
  return `${row!.id}.${createHmac("sha256", delivery.secret).update(`pms-booking:access:${row!.id}`).digest("base64url")}`;
}
it("shares exact nightly prices, child occupancy and policy snapshots", async () => {
  await cmd("room_type.save", { id: typeId, name: "Deluxe", capacity: 3 });
  const rate = record(await snapshot(), "rate", rateId).data;
  await cmd("rate.save", {
    ...rate,
    id: rateId,
    childBands: [
      { minAge: 0, maxAge: 5, price: 500 },
      { minAge: 6, maxAge: 17, price: 1000 },
    ],
  });
  const b = await bookPublic({ childAges: [4] });
  await cmd("rate.save", { ...rate, id: rateId, price: 20000 });
  const booked = await manageBooking(db, await token(b.id), now);
  expect(booked.rooms[0].nights[0].total).toBe(11235);
  expect(booked.rooms[0].childAges).toEqual([4]);
});
it("atomically confirms and queues email without creating money entries", async () => {
  const b = await bookPublic(),
    s = await snapshot();
  expect(records(s, "stay")).toHaveLength(1);
  expect(records(s, "guest_account")).toHaveLength(1);
  expect(records(s, "entry")).toHaveLength(0);
  expect(b.number).toMatch(/^PMS-/);
  expect(availability(s, typeId, "2026-09-05").available).toBe(0);
  expect(
    await db
      .prepare(
        "SELECT count(*) n FROM pms_booking_emails WHERE reservation_id=?",
      )
      .bind(b.id)
      .first("n"),
  ).toBe(1);
});
it("requires explicit publication for the public catalog", async () => {
  await cmd("booking.save", settings(false));
  expect((await catalog()).some((h) => h.id === propertyId)).toBe(
    false,
  );
  await cmd("booking.save", settings());
});
it("never exposes another Holding's booking through a token or confirmation", async () => {
  const b = await bookPublic();
  await expect(manageBooking(db, b.number, now)).rejects.toThrow(/access link/);
  await expect(
    manageBooking(db, (await token(b.id)) + "x", now),
  ).rejects.toThrow(/access link/);
  await applyMigrations(env.H002_DB, env.STAFF_TEST_MIGRATIONS);
  await expect(
    manageBooking(env.H002_DB, await token(b.id), now),
  ).rejects.toThrow(/access link/);
});
it("guest eligibility refuses a stay that is no longer reserved", async () => {
  const b = await bookPublic();
  const s = await snapshot();
  record(s, "stay", records(s, "stay")[0].id).data.state = "in_house";
  expect(cancellationEligibility(s, b.id, now).allowed).toBe(false);
});
it("filters inventory reads away from guest and financial history", async () => {
  await bookPublic();
  const s = await bookingSnapshot(db, propertyId, {
    arrival: "2026-10-01",
    departure: "2026-10-02",
    adults: 2,
    childAges: [],
    quantity: 1,
  });
  expect(
    s.records.every((r) =>
      ["room_type", "room", "rate", "block"].includes(r.kind),
    ),
  ).toBe(true);
});
it("retries email failures while keeping the booking confirmed", async () => {
  await db.prepare("UPDATE pms_booking_emails SET state='sent'").run();
  const b = await bookPublic();
  const fail = vi
    .fn<typeof fetch>()
    .mockResolvedValue(new Response("unavailable", { status: 503 }));
  await deliverBookingEmails(db, delivery, fail, now);
  expect((await manageBooking(db, await token(b.id), now)).state).toBe(
    "confirmed",
  );
  const send = vi
    .fn<typeof fetch>()
    .mockResolvedValue(new Response("{}", { status: 200 }));
  await deliverBookingEmails(db, delivery, send, now + 10000);
  expect(send).toHaveBeenCalledTimes(1);
  expect(JSON.parse(String(send.mock.calls[0][1]?.body)).text).toContain(
    "/manage#token=",
  );
  await deliverBookingEmails(db, delivery, send, now + 20000);
  expect(send).toHaveBeenCalledTimes(1);
});
it("delivers a queued confirmation in a release process without enabling live payments", async () => {
  await bookPublic();
  const send=vi.fn<typeof fetch>().mockResolvedValue(new Response('{}',{status:200}));
  vi.stubEnv('NODE_ENV','production');vi.stubEnv('PMS_STRIPE_LIVE_ENABLED','false');
  await deliverBookingEmails(db,delivery,send,now);
  expect(send).toHaveBeenCalledTimes(1);
  expect(JSON.parse(String(send.mock.calls[0][1]?.body)).subject).toContain('Booking confirmation');
});
it("expires access links", async () => {
  const b = await bookPublic();
  await expect(
    manageBooking(db, await token(b.id), now + 8 * 86400000),
  ).rejects.toThrow(/access link/);
  expect(
    (await manageBooking(db, await token(b.id), now + 8 * 86400000)).number,
  ).toBe(b.number);
});
it("rate limits abuse", async () => {
  await bookingRateLimit(db, "same-client", 1, now);
  await expect(bookingRateLimit(db, "same-client", 1, now)).rejects.toThrow(
    /Too many/,
  );
  await bookingRateLimit(db, "same-client", 1, now + 60000);
});
it("cancels oversized chunked public booking bodies before rate or reservation writes", async () => {
  const snapshot = async () => Promise.all([
    db.prepare("SELECT count(*)::int n FROM pms_booking_limits").first<number>("n"),
    db.prepare("SELECT count(*)::int n FROM pms_booking_receipts").first<number>("n"),
    db.prepare("SELECT count(*)::int n FROM pms_booking_tokens").first<number>("n"),
    db.prepare("SELECT count(*)::int n FROM pms_booking_emails").first<number>("n"),
    db.prepare("SELECT count(*)::int n FROM pms_records WHERE property_id=? AND kind='reservation'").bind(propertyId).first<number>("n"),
  ]);
  const before = await snapshot();
  let pulls = 0, cancelled = false;
  const body = new ReadableStream<Uint8Array>({
    pull(controller) {
      pulls++;
      controller.enqueue(new Uint8Array(pulls === 1 ? 70_000 : 60_001));
    },
    cancel() { cancelled = true; },
  });
  const request = new Request("https://hotel.example.test/api/public/booking/acme/reservations", {
    method: "POST",
    headers: { host: "hotel.example.test", origin: "https://hotel.example.test", "content-type": "application/json" },
    body,
    duplex: "half",
  } as RequestInit & { duplex: "half" });
  await expect(readBoundedPublicBookingBody(request)).rejects.toMatchObject({ status: 413, code: "BODY_TOO_LARGE" });
  expect(cancelled).toBe(true);
  expect(pulls).toBeLessThan(4);
  expect(await snapshot()).toEqual(before);
});
it("rejects short malformed UTF-8 booking JSON before rate or reservation writes", async () => {
  const snapshot = async () => Promise.all([
    db.prepare("SELECT count(*)::int n FROM pms_booking_limits").first<number>("n"),
    db.prepare("SELECT count(*)::int n FROM pms_booking_receipts").first<number>("n"),
    db.prepare("SELECT count(*)::int n FROM pms_booking_tokens").first<number>("n"),
    db.prepare("SELECT count(*)::int n FROM pms_booking_emails").first<number>("n"),
    db.prepare("SELECT count(*)::int n FROM pms_records WHERE property_id=? AND kind='reservation'").bind(propertyId).first<number>("n"),
  ]);
  const before = await snapshot();
  const encoded = new TextEncoder().encode(JSON.stringify({
    propertyId,
    quoteToken: "invalid-quote-fixture",
    guest: { name: "MalformedGuest", email: "guest@example.test", phone: "0123456789" },
    notes: "",
  }));
  const marker = new TextEncoder().encode('"name":"MalformedGuest"');
  const markerStart = encoded.findIndex((_value, index) => marker.every((byte, offset) => encoded[index + offset] === byte));
  expect(markerStart).toBeGreaterThanOrEqual(0);
  encoded[markerStart + new TextEncoder().encode('"name":"').length] = 0xff;
  expect(encoded.byteLength).toBeLessThan(120_000);
  expect(JSON.parse(new TextDecoder().decode(encoded))).toMatchObject({ guest: { name: expect.stringContaining("\uFFFD") } });
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      controller.enqueue(encoded);
      controller.close();
    },
  });
  const request = new Request("https://hotel.example.test/api/public/booking/acme/reservations", {
    method: "POST",
    headers: { host: "hotel.example.test", origin: "https://hotel.example.test", "content-type": "application/json", "Idempotency-Key": key() },
    body,
    duplex: "half",
  } as RequestInit & { duplex: "half" });
  await expect(readBoundedPublicBookingBody(request)).rejects.toMatchObject({ status: 422, code: "INVALID_ENCODING" });
  expect(await snapshot()).toEqual(before);
});
it("handles timezone cutoffs", async () => {
  expect(localDeadline("2026-07-01", "18:00", "America/New_York")).toBe(
    Date.parse("2026-07-01T22:00:00Z"),
  );
  expect(localDeadline("2026-01-01", "18:00", "America/New_York")).toBe(
    Date.parse("2026-01-01T23:00:00Z"),
  );
});

async function counterPackage(state:"active"|"draining"="active",endsAt:number|null=null) {
 const current=(await readCompanyPackageGrants(db,f.company)).find(grant=>grant.packageId==='pms');
 return packageGrantStore(db,{authorize:async()=>({userId:'isolated-counter-package-fixture'}),obligations:async()=>{throw Error('No test withdrawal witness');}}).apply({expectedVersion:current?.version??0,idempotencyKey:key(),
  grant:{companyId:f.company,packageId:'pms',packageVersion:1,state,startsAt:0,endsAt,version:(current?.version??0)+1,reason:'Native Hotel counter settlement review',evidence:'test:pms-counter-package'}});
}
it('package Booking directory publishes only guest hotel cards in ordinary active holdings',async()=>{
 vi.mocked(activeHoldingBindings).mockResolvedValue([{id:'h001',slug:'public-stays',displayName:'Private Holding Name'},{id:'h002',slug:'beta-secret',displayName:'Beta private'},{id:'h003',slug:'internal-secret',displayName:'Internal private'},{id:'h004',slug:'unregistered-secret',displayName:'Unregistered private'}]);
 try{
  vi.stubEnv('PMS_STRIPE_BOOKING_ENABLED','true');vi.stubEnv('ERPX_PMS_PACKAGE_ENFORCEMENT','enforced');
  expect((await publicBookingDirectory()).find(row=>row.id===propertyId)).toBeUndefined();await counterPackage();
  const directory=await publicBookingDirectory(),hotel=directory.find(row=>row.id===propertyId)!;
  expect(hotel).toMatchObject({slug:'public-stays',id:propertyId,name:'Test Hotel'});expect(Object.keys(hotel).sort()).toEqual(['address','description','id','images','name','slug']);
  expect(directory.every(row=>row.slug==='public-stays')).toBe(true);expect(JSON.stringify(directory)).not.toContain('Private Holding Name');
  await counterPackage('draining');expect((await publicBookingDirectory()).find(row=>row.id===propertyId)).toBeUndefined();
  vi.stubEnv('PMS_STRIPE_BOOKING_ENABLED','false');expect(await publicBookingDirectory()).toEqual([]);
 }finally{vi.mocked(activeHoldingBindings).mockResolvedValue([]);}
});
it('package Booking retains a shorter stay and cancellation while draining without POS or Finance management',async()=>{
 await counterPackage();vi.stubEnv('ERPX_PMS_PACKAGE_ENFORCEMENT','enforced');const booking=await bookPublic(),access=await token(booking.id);
 const stay=records(await snapshot(),'stay').find(row=>row.data.reservationId===booking.id)!;await counterPackage('draining');
 expect(await catalog()).toEqual([]);expect((await manageBooking(db,access,now+1000)).purchases).toEqual({newWork:false,settleExisting:true,history:true});
 expect((await manageBooking(db,access,now+1000)).editableRates.map(row=>row.id)).toContain(rateId);
 await expect(publicChangeQuote(db,access,'change',{items:[{stayId:stay.id,room:selection({departure:'2026-09-08'})}]},delivery,now+1000)).rejects.toMatchObject({code:'PACKAGE_DRAINING'});
 const reduced=await publicChangeQuote(db,access,'change',{items:[{stayId:stay.id,room:selection({departure:'2026-09-06'})}]},delivery,now+1000),changeKey=key();
 await confirmBookingChange(db,'acme',access,reduced.token,changeKey,delivery,now+1001);await confirmBookingChange(db,'acme',access,reduced.token,changeKey,delivery,now+1002);
 expect(record(await snapshot(),'stay',stay.id).data.departure).toBe('2026-09-06');
const reserved = records(await snapshot(), "stay").filter(st => st.data.reservationId === booking.id && st.data.state === "reserved");
const cancelQuote = await publicChangeQuote(db, access, "cancel", { items: reserved.map(st => ({ stayId: st.id })) }, delivery, now + 2000);
await confirmBookingChange(db, "acme", access, cancelQuote.token, key(), delivery, now + 2000);
expect((await manageBooking(db, access, now + 2000)).state).toBe("cancelled");
 expect((await readCompanyPackageGrants(db,f.company)).map(grant=>grant.packageId)).toEqual(['pms']);expect(await db.prepare('SELECT count(*) n FROM command_assertions').first()).toEqual({n:0});
});
it('package Booking retains unpaid mail and non-enumerating recovery until history is purchased',async()=>{
 const booking=await bookPublic(),access=await token(booking.id),send=vi.fn<typeof fetch>().mockImplementation(Object.assign(async()=>Response.json({id:'native-mail-only'}),{preconnect:fetch.preconnect}));
 const mail=await db.prepare('SELECT id,state,attempts FROM pms_booking_emails WHERE reservation_id=?').bind(booking.id).first<{id:string;state:string;attempts:number}>();
 vi.stubEnv('ERPX_PMS_PACKAGE_ENFORCEMENT','enforced');await expect(manageBooking(db,access,now+1000)).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});
 expect(await db.prepare('SELECT count(*) n FROM pms_booking_emails WHERE reservation_id=?').bind(booking.id).first()).toEqual({n:1});
 await db.prepare('UPDATE pms_booking_emails SET next_attempt_at=0 WHERE id=?').bind(mail!.id).run();
 const ownedSends=()=>send.mock.calls.filter(([,init])=>new Headers(init?.headers).get('Idempotency-Key')===`pms-booking-${mail!.id}`);
 await deliverBookingEmails(db,delivery,send,now+1000);expect(ownedSends()).toHaveLength(0);expect(await db.prepare('SELECT state,attempts,last_error FROM pms_booking_emails WHERE id=?').bind(mail!.id).first()).toEqual({state:'pending',attempts:mail!.attempts,last_error:'PACKAGE_REQUIRED'});
 await counterPackage();await counterPackage('draining');await db.prepare('UPDATE pms_booking_emails SET next_attempt_at=0 WHERE id=?').bind(mail!.id).run();await deliverBookingEmails(db,delivery,send,now+62000);expect(ownedSends()).toHaveLength(1);expect(await db.prepare('SELECT state FROM pms_booking_emails WHERE id=?').bind(mail!.id).first()).toEqual({state:'sent'});
});
it('package Booking keeps private documents, recovery and failed receipt mail after normal Hotel inactivation',async()=>{
 await counterPackage();vi.stubEnv('ERPX_PMS_PACKAGE_ENFORCEMENT','enforced');
 const booking=await bookPublic(),access=await token(booking.id);await counterPackage('draining');
const reserved = records(await snapshot(), "stay").filter(st => st.data.reservationId === booking.id && st.data.state === "reserved");
const cancelQuote = await publicChangeQuote(db, access, "cancel", { items: reserved.map(st => ({ stayId: st.id })) }, delivery, now + 1000);
await confirmBookingChange(db, "acme", access, cancelQuote.token, key(), delivery, now + 1000);
 const bills=records(await snapshot(),'guest_account').filter(row=>row.data.reservationId===booking.id);
 for(const bill of bills)await cmd('guest_account.close',{id:bill.id});
 const documents=await manageBooking(db,access,now+2000),document=await guestBookingDocument(db,access,{id:documents.documents[0].id},now+2000);
 const scope={companyId:f.company,packageId:'pms',packageVersion:1},grants=await readCompanyPackageGrants(db,f.company),current=grants.find(grant=>grant.packageId==='pms')!;
 const store=packageGrantStore(db,{authorize:async()=>({userId:'isolated-booking-history-provider'}),obligations:(tx,company,packageId)=>ownerPackageObligations(db,tx,company,packageId)});
 const change={companyId:f.company,expectedRevision:packageGrantRevision(f.company,grants),idempotencyKey:key(),changes:[{expectedVersion:current.version,grant:{...current,state:'inactive' as const,version:current.version+1,reason:'Hotel settlement completed; retain guest history',evidence:'test:guest-history-inactivation'}}]};
 await withOwnerPackageObligations(db,scope,async tx=>{expect((await readOwnerPackageObligations(db,tx,{...scope,now:Date.now()})).total).toBe(0);await store.batch.previewIn(tx,change);await store.batch.applyIn(tx,change,async()=>{});});
 expect((await manageBooking(db,access,now+3000)).purchases).toEqual({newWork:false,settleExisting:false,history:true});expect(await guestBookingDocument(db,access,{id:documents.documents[0].id},now+3000)).toEqual(document);
 expect(await catalog()).not.toContainEqual(expect.objectContaining({id:propertyId}));
 await expect(publicChangeQuote(db,access,'cancel',{items:[{stayId:documents.rooms[0].id}]},delivery,now+3000)).rejects.toMatchObject({code:'PACKAGE_INACTIVE'});
 const fail=vi.fn<typeof fetch>().mockResolvedValue(Response.json({error:'fixture delivery failure'},{status:503}));
 for(let attempt=0;attempt<8;attempt++){await db.prepare("UPDATE pms_booking_emails SET next_attempt_at=0 WHERE reservation_id=? AND state='pending'").bind(booking.id).run();await deliverBookingEmails(db,delivery,fail,now+4000+attempt*1000);}
 const failed=(await db.prepare('SELECT id,state,attempts FROM pms_booking_emails WHERE reservation_id=?').bind(booking.id).all<{id:string;state:string;attempts:number}>()).results;
 expect(failed.length).toBeGreaterThan(0);expect(failed.every(mail=>mail.state==='failed'&&mail.attempts===8)).toBe(true);
 for(const mail of failed)await cmd('booking.retry_email',{id:mail.id});
 await db.prepare("UPDATE pms_booking_emails SET next_attempt_at=0 WHERE reservation_id=? AND state='pending'").bind(booking.id).run();
 const send=vi.fn<typeof fetch>().mockResolvedValue(Response.json({id:'retained-private-receipt'}));await deliverBookingEmails(db,delivery,send,now+21000);
 expect((await db.prepare('SELECT state FROM pms_booking_emails WHERE reservation_id=?').bind(booking.id).all<{state:string}>()).results.every(mail=>mail.state==='sent')).toBe(true);
 expect((await readCompanyPackageGrants(db,f.company)).map(grant=>grant.state)).toEqual(['inactive']);
});
it('package Hotel-only counter work blocks unpurchased requests and settles draining funds after cashier revocation',async()=>{
 vi.stubEnv('POS_STRIPE_TEST_SECRET_KEY','sk_test_booking_fixture');
 await db.prepare("INSERT INTO pos_connections(company_id,account_id,livemode,charges_enabled,payouts_enabled,card_enabled,promptpay_enabled,state,payout_interval,thb_bank_ready) VALUES(?,'acct_hotel',false,true,true,true,true,'ready','daily',true)").bind(f.company).run();
 const reservation=await cmd('reservation.create',{guestId,source:'direct',rooms:[selection()]}),guestAccount=records(await snapshot(),'guest_account').find(item=>item.data.reservationId===reservation.id)!;
 let paymentId='';const fetcher=vi.fn(async(_url:string|URL|Request,init?:RequestInit)=>{
  expect(new Headers(init?.headers).get('Stripe-Account')).toBe('acct_hotel');
  if(init?.method==='POST'){paymentId=(init.body as URLSearchParams).get('metadata[pms_counter_payment_id]')!;return Response.json({id:'pi_package',status:'requires_action',next_action:{promptpay_display_qr_code:{data:'000201'}}});}
  return Response.json({id:'pi_package',status:'succeeded',amount_received:5000,currency:'thb',metadata:{pms_counter_payment_id:paymentId}});
 });vi.stubGlobal('fetch',fetcher);vi.stubEnv('ERPX_PMS_PACKAGE_ENFORCEMENT','enforced');
 const input={propertyId,guestAccountId:guestAccount.id,kind:'receipt',amountMinor:5000,payerEmail:'payer@example.test'};
 await expect(createPmsStripePayment(db,owner,input,key(),now)).rejects.toMatchObject({code:'PACKAGE_REQUIRED'});expect(fetcher).not.toHaveBeenCalled();expect(await db.prepare('SELECT count(*) n FROM pms_stripe_payments WHERE company_id=?').bind(f.company).first()).toEqual({n:0});
 await counterPackage();const payment=await createPmsStripePayment(db,owner,input,key(),now);await counterPackage('draining');
 await db.prepare('UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=?').bind(owner.assignmentId).run();
 await expect(pmsStripePaymentStatus(db,owner,payment.id,now+1000)).rejects.toMatchObject({code:'PMS_ACCESS_CHANGED'});
 await env.CONTROL_DB.prepare("INSERT INTO pos_stripe_routes(account_id,livemode,holding_id,company_id,created_at) VALUES('acct_hotel',false,'h001',?,0) ON CONFLICT(account_id,livemode) DO UPDATE SET holding_id=excluded.holding_id,company_id=excluded.company_id").bind(f.company).run();
 vi.stubEnv('POS_STRIPE_TEST_WEBHOOK_SECRET','whsec_package_counter_fixture');
 const eventId=key(),raw=JSON.stringify({id:eventId,type:'payment_intent.succeeded',account:'acct_hotel',livemode:false,created:Math.floor((now+1000)/1000),data:{object:{id:'pi_package',metadata:{pms_counter_payment_id:payment.id}}}}),timestamp=Math.floor(Date.now()/1000);
 const signature=`t=${timestamp},v1=${createHmac('sha256','whsec_package_counter_fixture').update(`${timestamp}.${raw}`).digest('hex')}`;
 expect(verifyPosStripeSignature(raw,signature,['whsec_package_counter_fixture'])).toBe(true);const ingestVerifiedEvent=async()=>{await db.prepare("INSERT INTO pos_stripe_events(id,account_id,livemode,company_id,event_type,payload_json,received_at) VALUES(?,?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING").bind(eventId,'acct_hotel',false,f.company,'payment_intent.succeeded',JSON.stringify({id:'pi_package',metadata:{pms_counter_payment_id:payment.id}}),Date.now()).run();await db.prepare("UPDATE pos_stripe_events SET provider_created_at=? WHERE id=?").bind(Math.floor((now+1000)/1000)*1000,eventId).run();await enqueue(db,f.company,'event',eventId);};await ingestVerifiedEvent();await ingestVerifiedEvent();await drainPos(db,'h001',8,f.company);await reconcilePmsStripePayment(db,payment.id,now+2000);
 expect(await db.prepare('SELECT count(*) n FROM pos_stripe_events WHERE id=? AND applied_at IS NOT NULL').bind(eventId).first()).toEqual({n:1});
 expect(record(await snapshot(),'guest_account',guestAccount.id).data.advance).toBe(5000);expect(await db.prepare('SELECT state FROM pms_stripe_payments WHERE id=?').bind(payment.id).first()).toEqual({state:'succeeded'});
 expect((await readCompanyPackageGrants(db,f.company)).map(grant=>grant.packageId)).toEqual(['pms']);expect(await db.prepare('SELECT count(*) n FROM command_assertions').first()).toEqual({n:0});
});
it('posts a counter PromptPay room payment and deposit only after Stripe confirms each intent',async()=>{
  vi.stubEnv('POS_STRIPE_TEST_SECRET_KEY','sk_test_booking_fixture');
  await db.prepare("INSERT INTO pos_connections(company_id,account_id,livemode,charges_enabled,payouts_enabled,card_enabled,promptpay_enabled,state,payout_interval,thb_bank_ready) VALUES(?, 'acct_hotel',false,true,true,true,true,'ready','daily',true)").bind(f.company).run();
  const reservation=await cmd('reservation.create',{guestId,source:'direct',rooms:[selection()]});
  const guestAccount=records(await snapshot(),'guest_account').find(item=>item.data.reservationId===reservation.id)!;
  let paid=false,activeId='',activeAmount=0,serial=0;
  vi.stubGlobal('fetch',vi.fn(async(url:string|URL|Request,init?:RequestInit)=>{
    expect(new Headers(init?.headers).get('Stripe-Account')).toBe('acct_hotel');
    if(init?.method==='POST'){
      const body=init.body as URLSearchParams;activeId=body.get('metadata[pms_counter_payment_id]')??'';activeAmount=Number(body.get('amount'));serial++;
      return new Response(JSON.stringify({id:`pi_counter_${serial}`,status:'requires_action',next_action:{promptpay_display_qr_code:{data:'000201010212'}}}));
    }
    return new Response(JSON.stringify({id:`pi_counter_${serial}`,status:paid?'succeeded':'requires_action',amount_received:paid?activeAmount:0,currency:'thb',metadata:{pms_counter_payment_id:activeId}}));
  }));
  const receipt=await createPmsStripePayment(db,owner,{propertyId,guestAccountId:guestAccount.id,kind:'receipt',amountMinor:5000,payerEmail:''},key(),now);
  expect(receipt.state).toBe('pending');expect(receipt.qrData).toBe('000201010212');expect(records(await snapshot(),'entry')).toHaveLength(0);
  paid=true;expect((await pmsStripePaymentStatus(db,owner,receipt.id,now+1000)).state).toBe('succeeded');
  paid=false;
  const deposit=await createPmsStripePayment(db,owner,{propertyId,guestAccountId:guestAccount.id,kind:'deposit',amountMinor:2000,payerEmail:''},key(),now+2000);
  paid=true;expect((await pmsStripePaymentStatus(db,owner,deposit.id,now+3000)).state).toBe('succeeded');
  const latest=record(await snapshot(),'guest_account',guestAccount.id);
  expect(latest.data.advance).toBe(5000);expect(latest.data.deposit).toBe(2000);
});

async function onlinePolicy(method:'full'|'deposit'='full',percent=30){
 vi.stubEnv('PMS_STRIPE_BOOKING_ENABLED','true');vi.stubEnv('POS_STRIPE_TEST_SECRET_KEY','sk_test_booking_fixture');
 await cmd('rate.save',{...record(await snapshot(),'rate',rateId).data,id:rateId,collection:{method,depositPercent:percent,changesAllowed:true}});
 await db.prepare("INSERT INTO pos_connections(company_id,account_id,livemode,charges_enabled,payouts_enabled,card_enabled,promptpay_enabled,state,payout_interval,thb_bank_ready) VALUES(?,'acct_hotel',false,true,true,true,true,'ready','daily',true) ON CONFLICT(company_id) DO NOTHING").bind(f.company).run();
 const sessions=new Map<string,{id:string;amount:number;paid:boolean}>();let serial=0;
 vi.stubGlobal('fetch',vi.fn(async(url:string|URL|Request,init?:RequestInit)=>{
  const path=new URL(String(url)).pathname;
  if(path.endsWith('/checkout/sessions')&&init?.method==='POST'){
   const body=new URLSearchParams(String(init.body)),id=body.get('metadata[pms_booking_payment_id]')!,cs=`cs_fixture_${++serial}`;
   expect(body.get('payment_method_types[0]')).toBe('card');expect(body.get('payment_method_types[1]')).toBe('promptpay');expect(body.has('payment_intent_data[application_fee_amount]')).toBe(false);
   sessions.set(cs,{id,amount:Number(body.get('line_items[0][price_data][unit_amount]')),paid:false});return Response.json({id:cs,url:`https://checkout.stripe.com/c/pay/${cs}`});
  }
  if(path.includes('/payment_intents/')){const cs=path.split('/').at(-1)!.replace('pi_','cs_'),s=sessions.get(cs)!;return Response.json({id:`pi_${cs.slice(3)}`,status:'succeeded',amount_received:s.amount,currency:'thb',metadata:{pms_booking_payment_id:s.id}});}
  if(path.endsWith('/expire'))return Response.json({id:path.split('/').at(-2),status:'expired'});
  const cs=path.split('/').at(-1)!,s=sessions.get(cs)!;
  return Response.json({id:cs,status:s.paid?'complete':'open',payment_status:s.paid?'paid':'unpaid',payment_intent:`pi_${cs.slice(3)}`});
 }));
 return {pay:()=>sessions.forEach(s=>s.paid=true)};
}
it('changes an unpaid future stay at equal price and releases only selected cancelled rooms',async()=>{
 await cmd('room.save',{number:'102',typeId,active:true});
 const b=await bookPublic({quantity:2}),access=await token(b.id),stays=records(await snapshot(),'stay').filter(st=>st.data.reservationId===b.id);
 const change=await publicChangeQuote(db,access,'change',{items:[{stayId:stays[0].id,room:selection({arrival:'2026-09-08',departure:'2026-09-10'})}]},delivery,now+1000);
 expect(change.proposal.dueNow).toBe(0);const k=key();await confirmBookingChange(db,'acme',access,change.token,k,delivery,now+1001);await confirmBookingChange(db,'acme',access,change.token,k,delivery,now+1002);
 const cancel=await publicChangeQuote(db,access,'cancel',{items:[{stayId:stays[1].id}]},delivery,now+2000);await confirmBookingChange(db,'acme',access,cancel.token,key(),delivery,now+2001);
 const s=await snapshot();expect(record(s,'stay',stays[0].id).data.arrival).toBe('2026-09-08');expect(record(s,'stay',stays[1].id).data.state).toBe('cancelled');expect(record(s,'reservation',b.id).data.state).toBe('confirmed');expect(records(s,'entry')).toHaveLength(0);
});




it('reviews and applies a staff group pickup date change within its held allotment without extra payment', async () => {
  const blockId = (await cmd('block.create', { name: 'Staff review group', typeId, from: '2026-09-03', to: '2026-09-08', releaseDate: '2026-09-02', quantity: 1 })).id;
  const booking = (await cmd('reservation.create', { guestId, source: 'phone', blockId, rooms: [selection({ arrival: '2026-09-03', departure: '2026-09-04' })] })).id;
  const stay = records(await snapshot(), 'stay').find(row => row.data.reservationId === booking)!;
  const body = { reservationId: booking, reason: 'Group moved its pickup dates', items: [{ stayId: stay.id, room: selection({ arrival: '2026-09-04', departure: '2026-09-06' }) }] };
  const proposal = await staffBookingChange(db, owner, 'acme', { ...body, action: 'change-quote' }, key(), now + 1000) as Awaited<ReturnType<typeof publicChangeQuote>>;
  expect(proposal.proposal.dueNow).toBe(0);
  const confirm = { reservationId: booking, reason: body.reason, action: 'change-confirm', proposalToken: proposal.token }, replayKey = key();
  const result = await staffBookingChange(db, owner, 'acme', confirm, replayKey, now + 1001);
  expect(await staffBookingChange(db, owner, 'acme', confirm, replayKey, now + 1002)).toEqual(result);
  const final = await snapshot();
  expect(record(final, 'stay', stay.id).data).toMatchObject({ arrival: '2026-09-04', departure: '2026-09-06' });
  expect(record(final, 'block', blockId).data.pickedStayIds).toEqual([stay.id]);
  expect(availability(final, typeId, '2026-09-03')).toMatchObject({ occupied: 0, held: 1 });
  expect(availability(final, typeId, '2026-09-04')).toMatchObject({ occupied: 1, held: 0 });
  expect(records(final, 'entry')).toEqual([]);
});

it('allows authorized staff to review an active private company rate while public offers exclude it', async () => {
  const privateRate = (await cmd('rate.save', { name: 'Company contract', typeId, from: '2026-09-01', to: '2026-12-31', price: 9000, market: 'company' })).id;
  const booking = (await cmd('reservation.create', { guestId, source: 'phone', rooms: [selection()] })).id;
  const stay = records(await snapshot(), 'stay').find(row => row.data.reservationId === booking)!;
  const proposal = await staffBookingChange(db, owner, 'acme', { action: 'change-quote', reservationId: booking, reason: 'Use approved company contract', items: [{ stayId: stay.id, room: selection({ rateId: privateRate }) }] }, key(), now + 1000) as Awaited<ReturnType<typeof publicChangeQuote>>;
  expect(proposal.proposal.items[0].quote?.lines[0].rateId).toBe(privateRate);
});

it('protects own group quota while an additional-payment date change is pending and applies it once after payment', async () => {
  vi.useFakeTimers({ toFake: ['Date'] }); vi.setSystemTime(now + 1500);
  const provider = await onlinePolicy();
  await cmd('guest.save', { id: guestId, name: 'Group Guest', email: 'group@example.test' });
  await cmd('room.save', { number: '102', typeId, active: true });
  const blockId = (await cmd('block.create', { name: 'Paid revision group', typeId, from: '2026-09-03', to: '2026-09-08', releaseDate: '2026-09-02', quantity: 1 })).id;
  const booking = (await cmd('reservation.create', { guestId, source: 'phone', blockId, rooms: [selection({ arrival: '2026-09-03', departure: '2026-09-04' })] })).id;
  const stay = records(await snapshot(), 'stay').find(row => row.data.reservationId === booking)!;
  const body = { action: 'change-quote', reservationId: booking, reason: 'Group requests two different nights', items: [{ stayId: stay.id, room: selection({ arrival: '2026-09-04', departure: '2026-09-06' }) }] };
  const proposal = await staffBookingChange(db, owner, 'acme', body, key(), now + 1000) as Awaited<ReturnType<typeof publicChangeQuote>>;
  expect(proposal.proposal.dueNow).toBe(21400);
  const pending = await staffBookingChange(db, owner, 'acme', { action: 'change-confirm', reservationId: booking, reason: body.reason, proposalToken: proposal.token }, key(), now + 1001) as { attemptToken: string };
  expect(pending.attemptToken).toBeTruthy();
  const held = await snapshot();
  expect(record(held, 'stay', stay.id).data.arrival).toBe('2026-09-03');
  expect(availability(held, typeId, '2026-09-04').available).toBe(1);
  await expect(cmd('reservation.create', { guestId, source: 'phone', blockId, rooms: [selection({ arrival: '2026-09-04', departure: '2026-09-06' })] })).rejects.toMatchObject({ code: 'PMS_BLOCK_UNAVAILABLE' });
  provider.pay();
  await bookingPaymentStatus(db, pending.attemptToken, delivery, now + 2000);
  await bookingPaymentStatus(db, pending.attemptToken, delivery, now + 2001);
  const final = await snapshot();
  expect(record(final, 'stay', stay.id).data).toMatchObject({ arrival: '2026-09-04', departure: '2026-09-06' });
  expect(record(final, 'block', blockId).data.pickedStayIds).toEqual([stay.id]);
  expect(records(final, 'entry').filter(row => row.data.kind === 'payment')).toHaveLength(1);
  expect(availability(final, typeId, '2026-09-04')).toMatchObject({ occupied: 1, held: 0, available: 1 });
});

it('deducts an existing manual room advance from additional collection during a staff booking review', async () => {
  await onlinePolicy();
  const booking = (await cmd('reservation.create', { guestId, source: 'phone', rooms: [selection()] })).id;
  const stay = records(await snapshot(), 'stay').find(row => row.data.reservationId === booking)!;
  const shiftId = (await cmd('shift.open', { name: 'Manual advance desk', opening: 0 })).id;
  await cmd('payment.receive', { guestAccountId: stay.data.guestAccountId, shiftId, amount: 1000, method: 'cash', reference: 'Existing room advance' });
  const proposal = await staffBookingChange(db, owner, 'acme', { action: 'change-quote', reservationId: booking, reason: 'Review with existing advance', items: [{ stayId: stay.id, room: selection() }] }, key(), now + 1000) as Awaited<ReturnType<typeof publicChangeQuote>>;
  expect(proposal.proposal.dueNow).toBe(20400);
  expect(proposal.proposal.refund).toBe(0);
  expect(records(await snapshot(), 'entry').filter(row => row.data.kind === 'payment')).toHaveLength(1);
});

it('retains a manual advance on pay-at-hotel review and rejects stale funding before confirmation', async () => {
  const booking = (await cmd('reservation.create', { guestId, source: 'phone', rooms: [selection()] })).id;
  const stay = records(await snapshot(), 'stay').find(row => row.data.reservationId === booking)!;
  const shiftId = (await cmd('shift.open', { name: 'Advance review desk', opening: 0 })).id;
  await cmd('payment.receive', { guestAccountId: stay.data.guestAccountId, shiftId, amount: 1000, method: 'cash', reference: 'Existing advance' });
  const body = { action: 'change-quote', reservationId: booking, reason: 'Review hotel collection with advance', items: [{ stayId: stay.id, room: selection() }] };
  const proposal = await staffBookingChange(db, owner, 'acme', body, key(), now + 1000) as Awaited<ReturnType<typeof publicChangeQuote>>;
  expect(proposal.proposal.dueNow).toBe(0);
  expect(proposal.proposal.refund).toBe(0);
  expect(proposal.proposal.items[0].dueAtHotel).toBe(20400);
  await cmd('payment.receive', { guestAccountId: stay.data.guestAccountId, shiftId, amount: 500, method: 'cash', reference: 'Later advance' });
  await expect(staffBookingChange(db, owner, 'acme', { action: 'change-confirm', reservationId: booking, reason: body.reason, proposalToken: proposal.token }, key(), now + 1001)).rejects.toMatchObject({ code: 'PMS_REFUND_FUNDING_CHANGED' });
  expect(record(await snapshot(), 'guest_account', stay.data.guestAccountId).data.advance).toBe(1500);
  expect(records(await snapshot(), 'refund')).toEqual([]);
});

it('requests excess manual advance refund on a staff revision without changing its issued receipt', async () => {
  const booking = (await cmd('reservation.create', { guestId, source: 'phone', rooms: [selection()] })).id;
  const stay = records(await snapshot(), 'stay').find(row => row.data.reservationId === booking)!;
  const shiftId = (await cmd('shift.open', { name: 'Refund review desk', opening: 0 })).id;
  await cmd('payment.receive', { guestAccountId: stay.data.guestAccountId, shiftId, amount: 15000, method: 'cash', reference: 'Original advance' });
  const original = (await db.prepare('SELECT id,snapshot_json FROM pms_documents WHERE property_id=? ORDER BY id').bind(propertyId).all()).results;
  const body = { action: 'change-quote', reservationId: booking, reason: 'Shorten manual booking', items: [{ stayId: stay.id, room: selection({ departure: '2026-09-06' }) }] };
  const proposal = await staffBookingChange(db, owner, 'acme', body, key(), now + 1000) as Awaited<ReturnType<typeof publicChangeQuote>>;
  expect(proposal.proposal.dueNow).toBe(0); expect(proposal.proposal.refund).toBe(4300);
  await staffBookingChange(db, owner, 'acme', { action: 'change-confirm', reservationId: booking, reason: body.reason, proposalToken: proposal.token }, key(), now + 1001);
  const refund = records(await snapshot(), 'refund')[0];
  expect(refund.data).toMatchObject({ amount: 4300, state: 'requested', requestedBy: owner.userId });
  expect(record(await snapshot(), 'guest_account', stay.data.guestAccountId).data.advance).toBe(15000);
  expect((await db.prepare('SELECT id,snapshot_json FROM pms_documents WHERE property_id=? ORDER BY id').bind(propertyId).all()).results).toEqual(original);
  await expect(cmd('refund.approve', { id: refund.id })).rejects.toMatchObject({ code: 'PMS_INDEPENDENT_APPROVER' });
  await cmd('refund.approve', { id: refund.id }, operationalReviewer);
  expect(record(await snapshot(), 'refund', refund.id).data.state).toBe('approved');
});

async function pendingGroupHoldFixture() {
  vi.useFakeTimers({ toFake: ['Date'] }); vi.setSystemTime(now + 1500);
  await onlinePolicy();
  await cmd('guest.save', { id: guestId, name: 'Pending Group Guest', email: 'pending-group@example.test' });
  await cmd('room.save', { number: '102', typeId, active: true });
  const blockId = (await cmd('block.create', { name: 'Protected group', typeId, from: '2026-09-03', to: '2026-09-08', releaseDate: '2026-09-02', quantity: 1 })).id;
  const booking = (await cmd('reservation.create', { guestId, source: 'phone', blockId, rooms: [selection({ arrival: '2026-09-03', departure: '2026-09-04' })] })).id;
  const stay = records(await snapshot(), 'stay').find(row => row.data.reservationId === booking)!;
  const body = { action: 'change-quote', reservationId: booking, reason: 'Keep paid revision hold private to its owner', items: [{ stayId: stay.id, room: selection({ arrival: '2026-09-04', departure: '2026-09-06' }) }] };
  const proposal = await staffBookingChange(db, owner, 'acme', body, key(), now + 1000) as Awaited<ReturnType<typeof publicChangeQuote>>;
  await staffBookingChange(db, owner, 'acme', { action: 'change-confirm', reservationId: booking, reason: body.reason, proposalToken: proposal.token }, key(), now + 1001);
  const s = await snapshot(), hold = records(s, 'block').find(row => row.data.bookingChangeId && !row.data.quotaOnly)!;
  expect(hold).toBeTruthy(); return { s, hold };
}

it('refuses staff pickup of an internal provider hold without changing its capacity or booking', async () => {
  const { s, hold } = await pendingGroupHoldFixture();
  await expect(cmd('reservation.create', { guestId, source: 'phone', blockId: hold.id, rooms: [selection({ arrival: hold.data.from, departure: hold.data.to })] })).rejects.toMatchObject({ code: 'PMS_BLOCK_UNAVAILABLE' });
  expect(await snapshot()).toEqual(s);
});

it('refuses ordinary staff release of an internal provider hold without changing its capacity or booking', async () => {
  const { s, hold } = await pendingGroupHoldFixture();
  await expect(cmd('block.release', { id: hold.id })).rejects.toMatchObject({ code: 'PMS_BLOCK_TYPE' });
  expect(await snapshot()).toEqual(s);
});


