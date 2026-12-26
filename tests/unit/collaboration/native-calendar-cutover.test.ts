import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const repoFile = (path: string) => fileURLToPath(new URL(`../../../${path}`, import.meta.url));
const read = (path: string) => readFileSync(repoFile(path), 'utf8');
const checkedIn = loadNativeApiPaths(repoFile('scripts/local/native-api-paths.json'));
const environment = {
  NODE_ENV: 'test' as const,
  ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(checkedIn, holdingHosts).paths,
};

describe('calendar native cutover', () => {
  it('pins the five GET templates and both POST templates', () => {
    for (const [method, path] of [
      ['GET', 'calendar'], ['GET', 'calendar/availability'], ['GET', 'calendar/announcements'],
      ['GET', 'calendar/appointments'], ['GET', 'calendar/hierarchy'], ['POST', 'calendar/announcements'],
      ['POST', 'calendar/appointments'],
    ] as const) expect(checkedIn.holdingPaths, `${method} ${path}`).toContainEqual({ method, path });
    expect(checkedIn.holdingPrefixes).toContain('calendar');
  });

  it('routes every calendar read and both writes per holding', () => {
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/calendar`;
      for (const suffix of ['', '/availability', '/announcements', '/appointments', '/hierarchy'])
        expect(nativeApiPath(environment, `${base}${suffix}`, hostname, 'GET'), `${hostname} GET ${base}${suffix}`).toBe(true);
      for (const suffix of ['/', '/availability/', '/bogus', '/bogus/deep', '/availability/extra', '/tasks', '/shifts'])
        expect(nativeApiPath(environment, `${base}${suffix}`, hostname, 'GET'), `${hostname} GET ${base}${suffix}`).toBe(true);
      expect(nativeApiPath(environment, `${base}/announcements`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(environment, `${base}/appointments`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(environment, base, 'unregistered.example.test', 'GET')).toBe(false);
      expect(nativeApiPath(environment, `/api/v1/holdings/${holdingSlug}/calendar-x`, hostname, 'GET')).toBe(false);
    }
  });

  it('maps all five native GET owner routes with exact handlers plus the catch-all', () => {
    const src = read('modules/collaboration/server/src/adapters/calendar_http.rs');
    for (const [path, handler] of [
      ['/api/v1/holdings/{holding_slug}/calendar', 'get(read_data)'],
      ['/api/v1/holdings/{holding_slug}/calendar/availability', 'get(read_availability)'],
      ['/api/v1/holdings/{holding_slug}/calendar/announcements', 'get(read_announcements)'],
      ['/api/v1/holdings/{holding_slug}/calendar/appointments', 'get(read_appointments)'],
      ['/api/v1/holdings/{holding_slug}/calendar/hierarchy', 'get(read_hierarchy)'],
      ['/api/v1/holdings/{holding_slug}/calendar/{*rest}', 'get(read_unknown)'],
    ] as const) {
      expect(src, path).toContain(`"${path}"`);
      expect(src, handler).toContain(handler);
    }
  });

  it('admits the social page milestones read the apps Calendar consumes', () => {
    expect(checkedIn.holdingPaths, 'GET page').toContainEqual({ method: 'GET', path: 'page' });
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/page`;
      expect(nativeApiPath(environment, base, hostname, 'GET'), `${hostname} GET ${base}`).toBe(true);
      expect(nativeApiPath(environment, `${base}?skipDay=1`, hostname, 'GET'), `${hostname} GET ${base}?skipDay=1`).toBe(true);
      expect(nativeApiPath(environment, base, hostname, 'POST')).toBe(false);
      expect(nativeApiPath(environment, base, 'unregistered.example.test', 'GET')).toBe(false);
      expect(nativeApiPath(environment, `${base}-x`, hostname, 'GET')).toBe(false);
    }
    const http = read('modules/collaboration/server/src/adapters/social_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/page"');
    expect(http).toContain('get(read_page_http)');
    expect(read('products/apps/ui-dioxus/src/calendar.rs')).toContain('"/page?skipDay=1"');
    expect(read('modules/collaboration/server/src/public/native-social-page.ts')).toContain('/page${search ? `?${search}` : \'\'}');
  });

  it('keeps every read dispatch kind behind the templates', () => {
    const src = read('modules/collaboration/server/src/adapters/calendar_backend.rs');
    expect(src).toContain('calendar_read_dispatch');
    for (const kind of ['CalendarReadKind::Data', 'CalendarReadKind::Availability', 'CalendarReadKind::Hierarchy', 'CalendarReadKind::PublishedAnnouncements'])
      expect(src, kind).toContain(kind);
  });

  it('pins both composition mounts, the purchase binding and the product mapping', () => {
    const src = read('platform/composition/src/native_lane_mounts.rs');
    for (const needle of [
      'calendar_http::calendar_router(calendar_targets)',
      'calendar_post_http::calendar_post_router(',
      'CalendarBackend::new',
      'SessionCalendarActorPort',
      '.with_purchase_holding(',
      'CalendarProduct::Other',
      'CalendarProduct::People',
      'PRIVATE_API_CALENDAR_CONFIGURATION_INVALID',
    ]) expect(src, needle).toContain(needle);
  });

  it('pins both POST owner routes (appointments gateway-flipped)', () => {
    const src = read('modules/collaboration/server/src/adapters/calendar_post_http.rs');
    for (const [path, handler] of [
      ['/api/v1/holdings/{holding_slug}/calendar/announcements', 'post(write_announcements)'],
      ['/api/v1/holdings/{holding_slug}/calendar/appointments', 'post(write_appointments)'],
    ] as const) {
      expect(src, path).toContain(`"${path}"`);
      expect(src, handler).toContain(handler);
    }
  });
});
