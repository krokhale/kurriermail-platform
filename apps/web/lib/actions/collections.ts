"use server";
import type { CollectionKind } from "@kurrier/engine";
import { decode, type FormState, handleAction } from "@kurrier/ui/forms";
import { revalidatePath } from "next/cache";
import { redirect } from "next/navigation";
import { z } from "zod";
import { davContext } from "../helpers/dav/context";
import { observeDav } from "../helpers/dav/events";
import { dictionaryFor } from "../i18n/dictionaries";

export async function createCollection(
  workspaceId: string,
  kind: CollectionKind,
  _state: FormState,
  data: FormData,
): Promise<FormState> {
  const dictionary = await dictionaryFor("en");
  const result = await handleAction(
    async () => {
      z.enum(["calendar", "addressbook"]).parse(kind);
      const fields = z
        .object({
          id: z.uuid(),
          name: z.string().trim().min(1).max(200),
          timeZone: z.string().max(100).optional(),
        })
        .parse(decode(data));
      const { engine, actor } = await davContext(workspaceId);
      const collection = await observeDav("collection.create", () =>
        engine.dav.collections.create(actor, fields.id, {
          kind,
          name: fields.name,
          ...(kind === "calendar" ? { timeZone: fields.timeZone || "UTC" } : {}),
        }),
      );
      return { success: true, data: { id: collection.id } };
    },
    () => dictionary.collections.failed,
  );
  if (result.success && result.data) {
    const base = `/en/w/${workspaceId}/dashboard/${kind === "calendar" ? "calendar" : "contacts"}`;
    revalidatePath(base, "layout");
    redirect(`${base}/${result.data.id}`);
  }
  return result;
}
