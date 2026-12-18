import { randomUUID } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { users } from "@kurrier/db/schema";
import { type CalendarEvent, type Contact, EngineError } from "@kurrier/engine";
import { workspaceMembers, workspaces } from "@kurrier/workspaces";
import { and, eq } from "drizzle-orm";
import { closeProductDatabase, productDatabase } from "../lib/helpers/database";
import { engineClient } from "../lib/helpers/engine/client";

const db = productDatabase();
const manifestFile = new URL("../../../local/seeded-pim.json", import.meta.url);
type Entry = { collectionId: string; objects: Record<string, string> };
let manifest: Record<string, Entry> = {};
try {
  manifest = JSON.parse(await readFile(manifestFile, "utf8"));
} catch (error) {
  if (!error || typeof error !== "object" || !("code" in error) || error.code !== "ENOENT")
    throw error;
}
const save = () => writeFile(manifestFile, JSON.stringify(manifest), { mode: 0o600 });
try {
  const [record] = await db
    .select({ workspace: workspaces, user: users })
    .from(workspaces)
    .innerJoin(workspaceMembers, eq(workspaceMembers.workspaceId, workspaces.id))
    .innerJoin(users, eq(users.id, workspaceMembers.userId))
    .where(
      and(
        eq(workspaces.name, "Acme Development"),
        eq(workspaceMembers.role, "owner"),
        eq(workspaceMembers.active, true),
      ),
    )
    .limit(1);
  if (
    !record?.user.email.startsWith("alice.dev.") ||
    !record.user.email.endsWith("@example.invalid") ||
    !record.workspace.engineTenantId ||
    record.workspace.subscription !== "active"
  )
    throw Error("Named synthetic workspace is not ready");
  let creator = record.user;
  try {
    const fixture = JSON.parse(
      await readFile(new URL("../../../local/bob-browser-fixture.json", import.meta.url), "utf8"),
    );
    if (
      typeof fixture.email !== "string" ||
      !/^bob\.dev\.[0-9]+@example\.invalid$/.test(fixture.email)
    )
      throw Error("Unexpected synthetic member fixture");
    const [bob] = await db
      .select({ user: users, member: workspaceMembers })
      .from(workspaceMembers)
      .innerJoin(users, eq(users.id, workspaceMembers.userId))
      .where(
        and(
          eq(workspaceMembers.workspaceId, record.workspace.id),
          eq(users.email, fixture.email),
          eq(workspaceMembers.active, true),
        ),
      )
      .limit(1);
    if (bob && bob.member.engineGeneration === bob.member.generation) creator = bob.user;
  } catch (error) {
    if (!error || typeof error !== "object" || !("code" in error) || error.code !== "ENOENT")
      throw error;
  }
  const engine = await engineClient();
  const actor = {
    authIssuer: creator.authIssuer,
    authSubject: creator.authSubject,
    tenantId: record.workspace.engineTenantId,
  };
  const session = await engine.dav.session(actor);
  if (!session.capabilities.contacts || !session.capabilities.calendar)
    throw Error("Contacts/Calendar fixture capability is not ready");
  const date = new Date();
  date.setUTCHours(0, 0, 0, 0);
  date.setUTCDate(date.getUTCDate() + ((8 - date.getUTCDay()) % 7 || 7));
  const day = (offset: number) =>
    new Date(date.getTime() + offset * 86400000).toISOString().slice(0, 10);
  for (const kind of ["addressbook", "calendar"] as const) {
    const key = `${record.workspace.id}:${creator.id}:${kind}`;
    manifest[key] ??= { collectionId: randomUUID(), objects: {} };
    const entry = manifest[key];
    await save();
    try {
      await engine.dav.collections.create(actor, entry.collectionId, {
        kind,
        name: kind === "calendar" ? "Acme calendar" : "Team directory",
        ...(kind === "calendar" ? { timeZone: "Asia/Kolkata" } : {}),
      });
    } catch (error) {
      if (!(error instanceof EngineError) || error.code !== "preconditionFailed") throw error;
      await engine.dav.collections.get(actor, entry.collectionId);
    }
    if (record.user.id !== creator.id && record.user.enginePrincipalId)
      await engine.management.collections.access.replace(
        actor.tenantId,
        entry.collectionId,
        record.user.enginePrincipalId,
        { read: true, modify: true },
        `dev-pim:${entry.collectionId}:${record.user.id}`,
      );
    const contacts: Record<string, Contact> = {
      maya: {
        fullName: "Maya Chen",
        givenName: "Maya",
        familyName: "Chen",
        emails: [{ value: "maya@team.example.invalid", label: "work" }],
        phones: [{ value: "+12025550101", label: "mobile" }],
        note: "Workspace welcome and team coordination. Synthetic development contact.",
      },
      jordan: {
        fullName: "Jordan Lee",
        givenName: "Jordan",
        familyName: "Lee",
        emails: [{ value: "jordan@team.example.invalid", label: "work" }],
        phones: [{ value: "+12025550102", label: "work" }],
        note: "Launch checklist and weekly planning. Synthetic development contact.",
      },
      priya: {
        fullName: "Priya Shah",
        givenName: "Priya",
        familyName: "Shah",
        emails: [{ value: "priya@design.example.invalid", label: "work" }],
        note: "Design reviews and product feedback. Synthetic development contact.",
      },
      sam: {
        fullName: "Sam Rivera",
        givenName: "Sam",
        familyName: "Rivera",
        emails: [{ value: "sam@support.example.invalid", label: "work" }],
        note: "Support handoff and shared inbox coordination. Synthetic development contact.",
      },
      alex: {
        fullName: "Alex Kim",
        givenName: "Alex",
        familyName: "Kim",
        emails: [{ value: "alex@team.example.invalid", label: "work" }],
        note: "Team catch-ups. Synthetic development contact.",
      },
    };
    const timed = (
      title: string,
      offset: number,
      start: string,
      end: string,
      location: string,
      recurrenceRule: string | null = null,
    ): CalendarEvent => ({
      title,
      allDay: false,
      start: `${day(offset)}T${start}`,
      end: `${day(offset)}T${end}`,
      timeZone: "Asia/Kolkata",
      location,
      description: "Synthetic local development event. No invitation or external message was sent.",
      recurrenceRule,
    });
    const events: Record<string, CalendarEvent> = {
      catchup: timed("Team catch-up", 0, "10:00", "10:30", "Team room", "FREQ=WEEKLY;COUNT=4"),
      design: timed("Design review", 1, "14:00", "15:00", "Design studio"),
      support: timed("Support handoff", 2, "16:00", "16:30", "Support room"),
      focus: timed("Focus time", 3, "09:00", "11:00", ""),
      planning: {
        title: "Launch planning",
        allDay: true,
        start: day(0),
        end: day(1),
        timeZone: "Asia/Kolkata",
        description: "Synthetic all-day planning. End date is exclusive.",
        location: "",
        recurrenceRule: null,
      },
    };
    const samples = kind === "addressbook" ? contacts : events;
    for (const [name, value] of Object.entries(samples)) {
      entry.objects[name] ??= randomUUID();
      const objectId = entry.objects[name];
      await save();
      try {
        await engine.dav.objects.get(actor, entry.collectionId, objectId);
        continue;
      } catch (error) {
        if (!(error instanceof EngineError) || error.status !== 404) throw error;
      }
      await engine.dav.objects.create(
        actor,
        entry.collectionId,
        objectId,
        kind === "addressbook" ? { contact: value as Contact } : { event: value as CalendarEvent },
      );
    }
  }
  console.log(
    "Synthetic Contacts/Calendar fixtures created through delegated engine APIs; existing resources preserved, no external invitations or delivery.",
  );
} finally {
  await closeProductDatabase();
}
