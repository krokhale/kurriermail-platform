import type { Collection, DavObject } from "@kurrier/engine";
import { ChevronLeft, ChevronRight } from "lucide-react";
import Link from "next/link";
import type { Dictionary } from "@/lib/i18n/dictionaries";
import { DavDelete } from "./dav-delete";
import { EventForm } from "./event-form";

export function CalendarView({
  workspaceId,
  collection,
  items,
  month,
  selected,
  editing,
  newId,
  dictionary,
}: {
  workspaceId: string;
  collection: Collection;
  items: DavObject[];
  month: string;
  selected: DavObject | null;
  editing: boolean;
  newId: string;
  dictionary: Dictionary;
}) {
  const base = `/en/w/${workspaceId}/dashboard/calendar/${collection.id}`;
  const text = dictionary.calendar;
  const timeZone = collection.timeZone ?? "UTC";
  const [year, index] = month.split("-").map(Number);
  const first = new Date(Date.UTC(year, index - 1, 1));
  const days = new Date(Date.UTC(year, index, 0)).getUTCDate();
  const padding = (first.getUTCDay() + 6) % 7;
  const key = (day: number) => `${month}-${String(day).padStart(2, "0")}`;
  const monthRoute = (offset: number) => {
    const date = new Date(Date.UTC(year, index - 1 + offset, 1));
    return `${date.getUTCFullYear()}-${String(date.getUTCMonth() + 1).padStart(2, "0")}`;
  };
  const dateKey = (value: string) => {
    const parts = new Intl.DateTimeFormat("en", {
      timeZone,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
    }).formatToParts(new Date(value));
    return `${parts.find((p) => p.type === "year")?.value}-${parts.find((p) => p.type === "month")?.value}-${parts.find((p) => p.type === "day")?.value}`;
  };
  const events = items
    .flatMap((item) =>
      (item.occurrences ?? []).map((occurrence) => ({
        item,
        occurrence,
        date:
          occurrence.allDay && occurrence.dateStart
            ? occurrence.dateStart
            : dateKey(occurrence.start),
      })),
    )
    .sort((a, b) => a.occurrence.start.localeCompare(b.occurrence.start));
  const onDay = (day: string) =>
    events.filter(
      ({ date, occurrence }) =>
        date <= day &&
        (occurrence.allDay && occurrence.dateEnd
          ? day < occurrence.dateEnd
          : day <=
            dateKey(
              new Date(
                Math.max(
                  new Date(occurrence.start).getTime(),
                  new Date(occurrence.end).getTime() - 1,
                ),
              ).toISOString(),
            )),
    );
  const eventLabel = (event: (typeof events)[number]) =>
    event.occurrence.allDay
      ? text.allDay
      : new Intl.DateTimeFormat("en", { timeZone, hour: "numeric", minute: "2-digit" }).format(
          new Date(event.occurrence.start),
        );
  const eventLink = (event: (typeof events)[number]) => (
    <Link
      key={`${event.item.id}-${event.occurrence.start}`}
      className="block min-h-10 truncate rounded-md bg-primary/10 px-2 py-1.5 text-sm leading-5 text-primary hover:bg-primary/20 sm:min-h-0 sm:py-0.5 sm:text-[11px] sm:leading-4"
      title={`${eventLabel(event)} · ${event.occurrence.title || text.noTitle}`}
      href={`${base}/${month}/${event.item.id}`}
    >
      <span className="tabular-nums">{eventLabel(event)}</span>{" "}
      {event.occurrence.title || text.noTitle}
    </Link>
  );
  return (
    <div className={`grid min-h-0 flex-1 ${editing ? "xl:grid-cols-[minmax(0,1fr)_24rem]" : ""}`}>
      <div
        className={`${editing ? "hidden xl:flex" : "flex"} min-h-0 min-w-0 flex-col overflow-y-auto p-4 sm:p-6`}
      >
        <div className="mb-5 flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="text-xl font-semibold">
              {new Intl.DateTimeFormat("en", {
                month: "long",
                year: "numeric",
                timeZone: "UTC",
              }).format(first)}
            </h2>
            <p className="mt-1 text-xs text-muted-foreground">{timeZone}</p>
          </div>
          <div className="flex gap-2">
            <Link
              className="rounded-md border p-2"
              aria-label={text.previous}
              href={`${base}/${monthRoute(-1)}`}
            >
              <ChevronLeft className="size-4" aria-hidden />
            </Link>
            <Link
              className="rounded-md border p-2"
              aria-label={text.next}
              href={`${base}/${monthRoute(1)}`}
            >
              <ChevronRight className="size-4" aria-hidden />
            </Link>
          </div>
        </div>
        <div
          className="hidden min-h-0 flex-1 grid-cols-7 overflow-hidden rounded-xl border sm:grid"
          style={{
            gridTemplateRows: `auto repeat(${Math.ceil((padding + days) / 7)}, minmax(0, 1fr))`,
          }}
        >
          {text.days.map((day) => (
            <div key={day} className="border-b px-3 py-2 text-xs font-medium text-muted-foreground">
              {day}
            </div>
          ))}
          {Array.from({ length: Math.ceil((padding + days) / 7) * 7 }, (_, cell) => {
            const day = cell - padding + 1;
            return (
              <div
                key={Date.UTC(year, index - 1, day)}
                className="min-h-0 min-w-0 overflow-y-auto border-r border-b p-1.5"
              >
                {day > 0 && day <= days && (
                  <>
                    <span className="block text-[11px] leading-3 tabular-nums text-muted-foreground">
                      {day}
                    </span>
                    <div className="mt-1 space-y-0.5">{onDay(key(day)).map(eventLink)}</div>
                  </>
                )}
              </div>
            );
          })}
        </div>
        <div className="space-y-5 sm:hidden">
          {Array.from({ length: days }, (_, i) => i + 1)
            .filter((day) => onDay(key(day)).length)
            .map((day) => (
              <section key={day}>
                <h3 className="mb-2 text-sm font-semibold">
                  {new Intl.DateTimeFormat("en", {
                    weekday: "long",
                    month: "short",
                    day: "numeric",
                    timeZone: "UTC",
                  }).format(new Date(`${key(day)}T00:00:00Z`))}
                </h3>
                <div className="space-y-2">{onDay(key(day)).map(eventLink)}</div>
              </section>
            ))}
        </div>
        {!events.length && <p className="mt-6 text-sm text-muted-foreground">{text.empty}</p>}
      </div>
      {editing && (
        <aside className="min-w-0 overflow-y-auto border-l p-6">
          <Link
            className="mb-5 inline-block text-sm text-primary underline"
            href={`${base}/${month}`}
          >
            {dictionary.collections.back}
          </Link>
          <h2 className="mb-5 text-xl font-semibold">{selected?.event?.title || text.new}</h2>
          {collection.myRights.modify && (!selected || selected.editable) ? (
            <>
              <EventForm
                key={selected?.etag ?? "new"}
                workspaceId={workspaceId}
                collectionId={collection.id}
                id={selected?.id ?? newId}
                item={selected}
                timeZone={timeZone}
                date={`${month}-01`}
                labels={text}
                common={dictionary.collections}
              />
              <p className="mt-4 text-xs text-muted-foreground">{text.series}</p>
            </>
          ) : (
            <>
              <p className="text-sm text-muted-foreground">
                {selected?.editable
                  ? dictionary.collections.readOnly
                  : dictionary.collections.rawReadOnly}
              </p>
              <dl className="mt-5 space-y-3 text-sm">
                <dt>{text.start}</dt>
                <dd>{selected?.event?.start}</dd>
                <dt>{text.end}</dt>
                <dd>{selected?.event?.end}</dd>
                <dt>{text.location}</dt>
                <dd>{selected?.event?.location}</dd>
              </dl>
              <p className="mt-5 whitespace-pre-wrap text-sm">{selected?.event?.description}</p>
            </>
          )}
          {selected && collection.myRights.modify && (
            <div className="mt-8 border-t pt-5">
              <DavDelete
                workspaceId={workspaceId}
                collectionId={collection.id}
                objectId={selected.id}
                etag={selected.etag}
                calendar
                labels={dictionary.collections}
              />
            </div>
          )}
        </aside>
      )}
    </div>
  );
}
