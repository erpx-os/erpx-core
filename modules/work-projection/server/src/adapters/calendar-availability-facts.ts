import "server-only";
import { nativeCalendarRead } from '@erpx/work-projection-ui/lib/native-calendar-read';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {
  lane29ContextFor,
  nativeMovedOccurrences,
  nativeOccurrenceException,
} from './native-lane-29/client';

/**
 * Owner-native occurrence reads retained for calendar reminders. The axum
 * lane 29 router executes the calendar SQL, the Company scope and the
 * projection; these adapters are a strict transport only. There is no
 * TypeScript SQL or fallback for these reads: an unavailable native route
 * fails closed with an ApiError. Calendar availability itself is served by
 * the native collaboration calendar backend (GET /calendar/availability);
 * its former TypeScript application/adapter chain is retired.
 */
export function readOccurrenceException(db: SqlDatabase, facts: {
        value1: string;
        value2: string;
        value3: string;
    }) {
    return nativeOccurrenceException(lane29ContextFor(db, facts.value2), facts.value2, facts.value1, facts.value3);
}

/** Occurrence-response reads remain on the already-native calendar read port. */
export function readOccurrenceResponse(facts: {
        value1: string;
        value2: string;
        value3: string;
        value4: string;
    }) {
    return nativeCalendarRead.read61(facts);
}

export function readMovedOccurrences(db: SqlDatabase, facts: {
        value1: string;
        value2: string;
    }) {
    return nativeMovedOccurrences(lane29ContextFor(db, facts.value2), facts.value2, facts.value1)
        .then(results => ({results}));
}
