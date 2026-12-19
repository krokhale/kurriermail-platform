"use server";
import { EngineError } from "@kurrier/engine";
import { decode, type FormState, handleAction } from "@kurrier/ui/forms";
import { revalidatePath } from "next/cache";
import { redirect } from "next/navigation";
import { z } from "zod";
import { davContext } from "../helpers/dav/context";
import { observeDav } from "../helpers/dav/events";
import { dictionaryFor } from "../i18n/dictionaries";

export async function saveEvent(
  workspaceId: string,
  collectionId: string,
  objectId: string,
  etag: string | null,
  month: string,
  _state: FormState,
  data: FormData,
): Promise<FormState> {
  const dictionary = await dictionaryFor("en");
  const result = await handleAction(
    async () => {
      z.uuid().parse(collectionId);
      z.uuid().parse(objectId);
      z.string()
        .regex(/^\d{4}-(0[1-9]|1[0-2])$/)
        .parse(month);
      const fields = z
        .object({
          title: z.string().trim().min(1).max(300),
          allDay: z.boolean(),
          start: z.string().min(10).max(30),
          end: z.string().min(10).max(30),
          timeZone: z.string().min(1).max(100),
          description: z.string().max(8192),
          location: z.string().max(500),
          recurrence: z.enum(["none", "daily", "weekly", "monthly", "keep"]),
        })
        .parse(decode(data, { booleans: ["allDay"] }));
      const { engine, actor } = await davContext(workspaceId);
      const { recurrence, ...event } = fields;
      const rule =
        recurrence === "keep"
          ? {}
          : { recurrenceRule: recurrence === "none" ? null : `FREQ=${recurrence.toUpperCase()}` };
      if (!etag && recurrence === "keep") throw Error("Invalid recurrence");
      await observeDav("calendar.event.save", () =>
        etag
          ? engine.dav.objects.update(actor, collectionId, objectId, etag, {
              event: { ...event, ...rule },
            })
          : engine.dav.objects.create(actor, collectionId, objectId, {
              event: { ...event, ...rule },
            }),
      );
      return { success: true, message: dictionary.collections.saved };
    },
    (error) =>
      error instanceof EngineError && error.code === "preconditionFailed"
        ? dictionary.collections.conflict
        : error instanceof z.ZodError ||
            (error instanceof EngineError && error.code === "invalidData")
          ? dictionary.collections.invalid
          : dictionary.collections.failed,
  );
  if (result.success) {
    revalidatePath(`/en/w/${workspaceId}/dashboard/calendar`, "layout");
    redirect(`/en/w/${workspaceId}/dashboard/calendar/${collectionId}/${month}/${objectId}`);
  }
  return result;
}
export async function deleteEvent(
  workspaceId: string,
  collectionId: string,
  objectId: string,
  etag: string,
) {
  const { engine, actor } = await davContext(workspaceId);
  await observeDav("calendar.event.delete", () =>
    engine.dav.objects.remove(actor, collectionId, objectId, etag),
  );
  revalidatePath(`/en/w/${workspaceId}/dashboard/calendar`, "layout");
}
