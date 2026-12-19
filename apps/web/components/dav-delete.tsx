"use client";
import { Button } from "@kurrier/ui";
import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { deleteEvent } from "@/lib/actions/calendar";
import { deleteContact } from "@/lib/actions/contacts";
import type { Dictionary } from "@/lib/i18n/dictionaries";
export function DavDelete({
  workspaceId,
  collectionId,
  objectId,
  etag,
  calendar,
  labels,
}: {
  workspaceId: string;
  collectionId: string;
  objectId: string;
  etag: string;
  calendar: boolean;
  labels: Dictionary["collections"];
}) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [failed, setFailed] = useState(false);
  return (
    <div>
      <Button
        variant="destructive"
        disabled={pending}
        onClick={() => {
          if (!confirm(labels.confirmDelete)) return;
          start(async () => {
            setFailed(false);
            try {
              await (calendar ? deleteEvent : deleteContact)(
                workspaceId,
                collectionId,
                objectId,
                etag,
              );
              router.push(
                `/en/w/${workspaceId}/dashboard/${calendar ? "calendar" : "contacts"}/${collectionId}`,
              );
              router.refresh();
            } catch {
              setFailed(true);
            }
          });
        }}
      >
        {labels.delete}
      </Button>
      {failed && (
        <p role="alert" className="mt-2 text-sm text-destructive">
          {labels.conflict}
        </p>
      )}
    </div>
  );
}
