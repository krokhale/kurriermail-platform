"use client";
import type { DavObject } from "@kurrier/engine";
import { Checkbox, ReusableForm, TextInput } from "@kurrier/ui/mantine";
import { useState } from "react";
import { saveEvent } from "@/lib/actions/calendar";
import type { Dictionary } from "@/lib/i18n/dictionaries";

function EventTiming({
  event,
  timeZone,
  date,
  labels,
}: {
  event?: NonNullable<DavObject["event"]>;
  timeZone: string;
  date: string;
  labels: Dictionary["calendar"];
}) {
  const [allDay, setAllDay] = useState(event?.allDay ?? false);
  const start = event?.start ?? `${date}T09:00`;
  const end = event?.end ?? `${date}T10:00`;
  const dateValue = (value: string) =>
    allDay ? value.slice(0, 10) : value.includes("T") ? value : `${value}T09:00`;
  return (
    <div className="grid gap-4">
      <Checkbox
        name="allDay"
        label={labels.allDay}
        checked={allDay}
        onChange={(e) => setAllDay(e.currentTarget.checked)}
      />
      <div className="grid gap-4 sm:grid-cols-2">
        <TextInput
          key={`start-${allDay}`}
          name="start"
          label={labels.start}
          type={allDay ? "date" : "datetime-local"}
          defaultValue={dateValue(start)}
          required
        />
        <TextInput
          key={`end-${allDay}`}
          name="end"
          label={allDay ? labels.endDate : labels.end}
          type={allDay ? "date" : "datetime-local"}
          defaultValue={dateValue(end)}
          required
        />
      </div>
      <TextInput
        name="timeZone"
        label={labels.timeZone}
        defaultValue={event?.timeZone ?? timeZone}
        required
        maxLength={100}
      />
    </div>
  );
}
export function EventForm({
  workspaceId,
  collectionId,
  id,
  item,
  timeZone,
  date,
  labels,
  common,
}: {
  workspaceId: string;
  collectionId: string;
  id: string;
  item?: DavObject | null;
  timeZone: string;
  date: string;
  labels: Dictionary["calendar"];
  common: Dictionary["collections"];
}) {
  const event = item?.event;
  const [objectId] = useState(id);
  const rules = { daily: "FREQ=DAILY", weekly: "FREQ=WEEKLY", monthly: "FREQ=MONTHLY" };
  const repeating =
    Object.entries(rules).find(([, rule]) => rule === event?.recurrenceRule)?.[0] ??
    (event?.recurrenceRule ? "keep" : "none");
  return (
    <ReusableForm
      action={saveEvent.bind(
        null,
        workspaceId,
        collectionId,
        objectId,
        item?.etag ?? null,
        date.slice(0, 7),
      )}
      fields={[
        {
          name: "title",
          label: labels.eventTitle,
          props: { required: true, defaultValue: event?.title ?? "", maxLength: 300 },
        },
        {
          kind: "custom",
          name: "timing",
          component: EventTiming,
          props: { event, timeZone, date, labels },
        },
        {
          name: "location",
          label: labels.location,
          props: { defaultValue: event?.location ?? "", maxLength: 500 },
        },
        {
          kind: "textarea",
          name: "description",
          label: labels.descriptionField,
          props: { defaultValue: event?.description ?? "", maxLength: 8192, minRows: 3 },
        },
        {
          kind: "select",
          name: "recurrence",
          label: labels.repeats,
          options: [
            { value: "none", label: labels.never },
            { value: "daily", label: labels.daily },
            { value: "weekly", label: labels.weekly },
            { value: "monthly", label: labels.monthly },
            ...(repeating === "keep" ? [{ value: "keep", label: labels.custom }] : []),
          ],
          props: { defaultValue: repeating, allowDeselect: false, required: true },
        },
      ]}
      submitButtonProps={{ submitLabel: item ? common.save : labels.create }}
    />
  );
}
