import { z } from "zod";
import type { Actor, PageOptions } from "./types";

const id = z.uuid();
export const collectionKind = z.enum(["calendar", "addressbook"]);
export type CollectionKind = z.infer<typeof collectionKind>;
export const collectionSchema = z.object({
  id,
  kind: collectionKind,
  name: z.string(),
  timeZone: z.string().nullable(),
  state: z.string(),
  etag: z.string(),
  myRights: z.object({ read: z.boolean(), modify: z.boolean() }),
});
const contactValue = z.object({
  value: z.string(),
  label: z.string().optional(),
});
export const contactSchema = z.object({
  fullName: z.string(),
  givenName: z.string().optional(),
  familyName: z.string().optional(),
  emails: z.array(contactValue).optional(),
  phones: z.array(contactValue).optional(),
  note: z.string().optional(),
  birthday: z.string().nullable().optional(),
});
export const eventSchema = z.object({
  title: z.string(),
  description: z.string().optional(),
  location: z.string().optional(),
  allDay: z.boolean(),
  start: z.string(),
  end: z.string().nullable(),
  timeZone: z.string(),
  recurrenceRule: z.string().nullable().optional(),
});
const occurrence = z.object({
  start: z.string(),
  end: z.string(),
  allDay: z.boolean(),
  dateStart: z.string().nullable().optional(),
  dateEnd: z.string().nullable().optional(),
  recurrenceId: z.string().nullable().optional(),
  title: z.string(),
  description: z.string().optional(),
  location: z.string().optional(),
});
export const davObjectSchema = z.object({
  id,
  name: z.string(),
  uid: z.string(),
  etag: z.string(),
  kind: collectionKind,
  editable: z.boolean(),
  contact: contactSchema.optional(),
  event: eventSchema.optional(),
  occurrences: z.array(occurrence).optional(),
  data: z.string().optional(),
});
export type Collection = z.infer<typeof collectionSchema>;
type ContactValue = { value: string; label?: "home" | "work" | "other" | "mobile" };
export type Contact = Omit<z.infer<typeof contactSchema>, "emails" | "phones"> & {
  emails?: ContactValue[];
  phones?: ContactValue[];
};
// Raw VEVENT summaries may have no explicit DTEND. Typed writes require one.
export type CalendarEvent = Omit<z.infer<typeof eventSchema>, "end"> & { end: string };
export type DavObject = z.infer<typeof davObjectSchema>;
export type RequestOptions = {
  actor?: Actor;
  method?: "GET" | "PUT" | "POST" | "PATCH" | "DELETE";
  body?: unknown;
  key?: string;
  condition?: { match: string } | { create: true };
};
export type EngineRequest = (path: string, options?: RequestOptions) => Promise<unknown>;
export function createDavClient(request: EngineRequest) {
  const collectionPath = (collection: string) => `/dav/v1/collections/${id.parse(collection)}`;
  const objectPath = (collection: string, object: string) =>
    `${collectionPath(collection)}/objects/${id.parse(object)}`;
  function query(
    path: string,
    options: PageOptions & { kind?: CollectionKind; start?: string; end?: string } = {},
  ) {
    const params = new URLSearchParams();
    if (options.limit !== undefined)
      params.set("limit", String(z.number().int().min(1).max(100).parse(options.limit)));
    if (options.cursor) params.set("cursor", z.string().max(2048).parse(options.cursor));
    if (options.kind) params.set("kind", collectionKind.parse(options.kind));
    if (Boolean(options.start) !== Boolean(options.end))
      throw Error("Paired calendar bounds required");
    if (options.start) params.set("start", z.iso.datetime().parse(options.start));
    if (options.end) params.set("end", z.iso.datetime().parse(options.end));
    return `${path}?${params}`;
  }
  return {
    session: async (actor: Actor) =>
      z
        .object({
          capabilities: z.object({
            contacts: z.boolean(),
            calendar: z.boolean(),
            changes: z.boolean(),
            recurrenceQuery: z.boolean(),
            events: z.boolean(),
            scheduling: z.boolean(),
            nativeDav: z.boolean(),
          }),
          collectionsUrl: z.string(),
        })
        .parse(await request("/dav/v1/session", { actor })),
    collections: {
      list: async (actor: Actor, options: PageOptions & { kind?: CollectionKind } = {}) =>
        z
          .object({ list: z.array(collectionSchema), nextCursor: z.string().nullable() })
          .parse(await request(query("/dav/v1/collections", options), { actor })),
      get: async (actor: Actor, collection: string) =>
        z
          .object({ collection: collectionSchema })
          .parse(await request(collectionPath(collection), { actor })).collection,
      create: async (
        actor: Actor,
        collection: string,
        input: { kind: CollectionKind; name: string; timeZone?: string },
      ) =>
        z.object({ collection: collectionSchema }).parse(
          await request(collectionPath(collection), {
            actor,
            method: "PUT",
            condition: { create: true },
            body: z
              .object({
                kind: collectionKind,
                name: z.string().trim().min(1).max(200),
                timeZone: z.string().max(100).optional(),
              })
              .strict()
              .parse(input),
          }),
        ).collection,
    },
    objects: {
      list: async (
        actor: Actor,
        collection: string,
        options: PageOptions & { start?: string; end?: string } = {},
      ) =>
        z
          .object({
            collectionId: id,
            state: z.string(),
            list: z.array(davObjectSchema),
            nextCursor: z.string().nullable(),
          })
          .parse(await request(query(`${collectionPath(collection)}/objects`, options), { actor })),
      get: async (actor: Actor, collection: string, object: string) =>
        z
          .object({ object: davObjectSchema })
          .parse(await request(objectPath(collection, object), { actor })).object,
      create: async (
        actor: Actor,
        collection: string,
        object: string,
        input: { contact: Contact } | { event: CalendarEvent } | { data: string },
      ) =>
        z.object({ object: davObjectSchema }).parse(
          await request(objectPath(collection, object), {
            actor,
            method: "PUT",
            condition: { create: true },
            body: input,
          }),
        ).object,
      update: async (
        actor: Actor,
        collection: string,
        object: string,
        etag: string,
        input: { contact: Partial<Contact> } | { event: Partial<CalendarEvent> },
      ) =>
        z.object({ object: davObjectSchema }).parse(
          await request(objectPath(collection, object), {
            actor,
            method: "PATCH",
            condition: { match: etag },
            body: input,
          }),
        ).object,
      remove: async (actor: Actor, collection: string, object: string, etag: string) =>
        z.object({ deleted: z.literal(true), id, state: z.string() }).parse(
          await request(objectPath(collection, object), {
            actor,
            method: "DELETE",
            condition: { match: etag },
          }),
        ),
      changes: async (actor: Actor, collection: string, sinceState: string) => {
        const params = new URLSearchParams({
          sinceState: z.string().max(2048).parse(sinceState),
          limit: "100",
        });
        return z
          .object({
            collectionId: id,
            oldState: z.string(),
            newState: z.string(),
            hasMoreChanges: z.boolean(),
            changed: z.array(z.object({ id, etag: z.string() })),
            deleted: z.array(id),
          })
          .parse(await request(`${collectionPath(collection)}/changes?${params}`, { actor }));
      },
    },
  };
}
