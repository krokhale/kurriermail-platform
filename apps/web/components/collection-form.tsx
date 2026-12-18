"use client";
import type { CollectionKind } from "@kurrier/engine";
import { ReusableForm } from "@kurrier/ui/mantine";
import { useState } from "react";
import { createCollection } from "@/lib/actions/collections";
import type { Dictionary } from "@/lib/i18n/dictionaries";
export function CollectionForm({
  workspaceId,
  id,
  kind,
  labels,
}: {
  workspaceId: string;
  id: string;
  kind: CollectionKind;
  labels: Dictionary["collections"];
}) {
  const [externalId] = useState(id);
  return (
    <ReusableForm
      action={createCollection.bind(null, workspaceId, kind)}
      fields={[
        { name: "id", props: { type: "hidden", value: externalId } },
        { name: "name", label: labels.name, props: { required: true, maxLength: 200 } },
        ...(kind === "calendar"
          ? [
              {
                name: "timeZone",
                label: labels.timeZone,
                props: { required: true, defaultValue: "UTC", description: labels.timeZoneHelp },
              },
            ]
          : []),
      ]}
      submitButtonProps={{
        submitLabel: kind === "calendar" ? labels.createCalendar : labels.createBook,
      }}
    />
  );
}
