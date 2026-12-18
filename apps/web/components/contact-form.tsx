"use client";
import type { DavObject } from "@kurrier/engine";
import { ReusableForm } from "@kurrier/ui/mantine";
import { useState } from "react";
import { saveContact } from "@/lib/actions/contacts";
import type { Dictionary } from "@/lib/i18n/dictionaries";
export function ContactForm({
  workspaceId,
  collectionId,
  id,
  item,
  labels,
  common,
}: {
  workspaceId: string;
  collectionId: string;
  id: string;
  item?: DavObject | null;
  labels: Dictionary["contacts"];
  common: Dictionary["collections"];
}) {
  const contact = item?.contact;
  const [objectId] = useState(id);
  return (
    <ReusableForm
      action={saveContact.bind(null, workspaceId, collectionId, objectId, item?.etag ?? null)}
      fields={[
        {
          name: "fullName",
          label: labels.fullName,
          props: {
            required: true,
            defaultValue: contact?.fullName ?? "",
            maxLength: 300,
            autoComplete: "name",
          },
        },
        {
          name: "givenName",
          label: labels.givenName,
          props: {
            defaultValue: contact?.givenName ?? "",
            maxLength: 200,
            autoComplete: "given-name",
          },
        },
        {
          name: "familyName",
          label: labels.familyName,
          props: {
            defaultValue: contact?.familyName ?? "",
            maxLength: 200,
            autoComplete: "family-name",
          },
        },
        {
          name: "email",
          label: labels.email,
          props: {
            type: "email",
            defaultValue: contact?.emails?.[0]?.value ?? "",
            autoComplete: "email",
          },
        },
        {
          name: "phone",
          label: labels.phone,
          props: {
            defaultValue: contact?.phones?.[0]?.value ?? "",
            maxLength: 100,
            autoComplete: "tel",
          },
        },
        {
          kind: "textarea",
          name: "note",
          label: labels.note,
          props: { defaultValue: contact?.note ?? "", maxLength: 8192, minRows: 3 },
        },
      ]}
      submitButtonProps={{ submitLabel: item ? common.save : labels.create }}
    />
  );
}
