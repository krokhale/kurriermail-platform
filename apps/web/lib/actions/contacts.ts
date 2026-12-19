"use server";
import { EngineError } from "@kurrier/engine";
import { decode, type FormState, handleAction } from "@kurrier/ui/forms";
import { revalidatePath } from "next/cache";
import { redirect } from "next/navigation";
import { z } from "zod";
import { contactChanges } from "../helpers/dav/contact-fields";
import { davContext } from "../helpers/dav/context";
import { observeDav } from "../helpers/dav/events";
import { dictionaryFor } from "../i18n/dictionaries";

export async function saveContact(
  workspaceId: string,
  collectionId: string,
  objectId: string,
  etag: string | null,
  _state: FormState,
  data: FormData,
): Promise<FormState> {
  const dictionary = await dictionaryFor("en");
  const result = await handleAction(
    async () => {
      z.uuid().parse(collectionId);
      z.uuid().parse(objectId);
      const { engine, actor } = await davContext(workspaceId);
      const current = etag ? await engine.dav.objects.get(actor, collectionId, objectId) : null;
      if (current && (current.etag !== etag || !current.editable))
        throw new EngineError("preconditionFailed", 412);
      const { contact, fields } = contactChanges(decode(data), current?.contact);
      if (!Object.keys(contact).length) return { success: true };
      await observeDav("contact.save", () =>
        etag
          ? engine.dav.objects.update(actor, collectionId, objectId, etag, { contact })
          : engine.dav.objects.create(actor, collectionId, objectId, {
              contact: { ...contact, fullName: fields.fullName },
            }),
      );
      return { success: true };
    },
    (error) =>
      error instanceof EngineError && error.code === "preconditionFailed"
        ? dictionary.collections.conflict
        : error instanceof EngineError && error.code === "unsupportedEdit"
          ? dictionary.collections.rawReadOnly
          : error instanceof z.ZodError
            ? dictionary.collections.invalid
            : dictionary.collections.failed,
  );
  if (result.success) {
    const base = `/en/w/${workspaceId}/dashboard/contacts/${collectionId}`;
    revalidatePath(`/en/w/${workspaceId}/dashboard/contacts`, "layout");
    redirect(`${base}/${objectId}`);
  }
  return result;
}
export async function deleteContact(
  workspaceId: string,
  collectionId: string,
  objectId: string,
  etag: string,
) {
  const { engine, actor } = await davContext(workspaceId);
  await observeDav("contact.delete", () =>
    engine.dav.objects.remove(actor, collectionId, objectId, etag),
  );
  revalidatePath(`/en/w/${workspaceId}/dashboard/contacts`, "layout");
}
