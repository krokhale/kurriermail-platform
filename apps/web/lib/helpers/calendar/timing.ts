export type Timing = {
  allDay: boolean;
  start: string;
  end: string;
  timed?: { start: string; end: string; dateStart: string; dateEnd: string };
};
function dayOffset(value: string, days: number) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return value;
  const date = new Date(`${value}T00:00:00Z`);
  if (!Number.isFinite(date.getTime()) || date.toISOString().slice(0, 10) !== value) return value;
  date.setUTCDate(date.getUTCDate() + days);
  return date.toISOString().slice(0, 10);
}
export function switchTimingMode(current: Timing, allDay: boolean): Timing {
  if (current.allDay === allDay) return current;
  if (allDay) {
    const start = current.start.slice(0, 10);
    const endDate = current.end.slice(0, 10);
    const endClock = current.end.split("T")[1] ?? "";
    // A timed event occupies its end date unless it ends exactly at midnight.
    const end = endClock && !/^00:00(?::00)?$/.test(endClock) ? dayOffset(endDate, 1) : endDate;
    return {
      allDay: true,
      start,
      end,
      timed: { start: current.start, end: current.end, dateStart: start, dateEnd: end },
    };
  }
  if (
    current.timed &&
    current.start === current.timed.dateStart &&
    current.end === current.timed.dateEnd
  )
    return { allDay: false, start: current.timed.start, end: current.timed.end };
  const startClock = current.timed?.start.split("T")[1] || "09:00";
  const endClock = current.timed?.end.split("T")[1] || "10:00";
  const endDate = /^00:00(?::00)?$/.test(endClock) ? current.end : dayOffset(current.end, -1);
  return {
    allDay: false,
    start: current.start ? `${current.start}T${startClock}` : "",
    end: current.end ? `${endDate}T${endClock}` : "",
  };
}
