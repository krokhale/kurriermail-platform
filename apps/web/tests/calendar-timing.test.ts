import assert from "node:assert/strict";
import test from "node:test";
import { switchTimingMode } from "../lib/helpers/calendar/timing";

test("new and existing edited timings survive an all-day round trip", () => {
  for (const start of ["2026-12-22T11:15", "2027-01-07T15:30:45"]) {
    const end = `${start.slice(0, 10)}T17:45`;
    const timed = { allDay: false, start, end };
    const allDay = switchTimingMode(timed, true);
    assert.equal(allDay.start, start.slice(0, 10));
    assert.equal(allDay.end, start.startsWith("2026") ? "2026-12-23" : "2027-01-08");
    assert.deepEqual(switchTimingMode(allDay, false), timed);
  }
});

test("changing dates in all-day mode preserves those dates and remembered clocks", () => {
  const allDay = switchTimingMode(
    { allDay: false, start: "2026-12-22T11:00", end: "2026-12-22T12:00" },
    true,
  );
  assert.deepEqual(switchTimingMode({ ...allDay, start: "2026-12-28", end: "2026-12-30" }, false), {
    allDay: false,
    start: "2026-12-28T11:00",
    end: "2026-12-29T12:00",
  });
});

test("existing multi-day all-day dates retain their exclusive end on round trip", () => {
  const original = { allDay: true, start: "2026-12-30", end: "2027-01-02" };
  const roundTrip = switchTimingMode(switchTimingMode(original, false), true);
  assert.equal(roundTrip.start, original.start);
  assert.equal(roundTrip.end, original.end);
});

test("midnight end does not add another occupied day; incomplete values remain editable", () => {
  const midnight = { allDay: false, start: "2026-12-22T11:00", end: "2026-12-23T00:00:00" };
  assert.equal(switchTimingMode(midnight, true).end, "2026-12-23");
  assert.deepEqual(switchTimingMode(switchTimingMode(midnight, true), false), midnight);
  const empty = { allDay: false, start: "", end: "" };
  assert.deepEqual(switchTimingMode(switchTimingMode(empty, true), false), empty);
});
