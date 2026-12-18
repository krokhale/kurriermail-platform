import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError } from "@kurrier/engine";
import { contactChanges } from "../lib/helpers/dav/contact-fields";
import { engineClient } from "../lib/helpers/engine/client";

test("real SDK preserves imported contact properties, conditional edits, collection grants and date-only events", async () => {
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname,
    "/kurriermail_product_test",
  );
  const engine = await engineClient();
  const suffix = randomUUID();
  const tenant = (
    await engine.management.tenants.upsert(
      suffix,
      { displayName: "Synthetic PIM integration", active: true },
      randomUUID(),
    )
  ).resource.id;
  const principals = [];
  for (const name of ["alice", "bob"]) {
    const principal = (
      await engine.management.principals.upsert(
        `${name}-${suffix}`,
        {
          authIssuer: "http://127.0.0.1:4120/api/auth",
          authSubject: `${name}-${suffix}`,
          active: true,
        },
        randomUUID(),
      )
    ).resource;
    await engine.management.members.set(tenant, principal.id, true, randomUUID());
    principals.push(principal);
  }
  const actor = (name: string) => ({
    tenantId: tenant,
    authIssuer: "http://127.0.0.1:4120/api/auth",
    authSubject: `${name}-${suffix}`,
  });
  const alice = actor("alice"),
    bob = actor("bob");
  try {
    const book = await engine.dav.collections.create(alice, randomUUID(), {
      kind: "addressbook",
      name: "Synthetic imported contacts",
    });
    assert.equal(book.timeZone, null);
    assert.equal((await engine.dav.collections.list(bob)).list.length, 0);
    const objectId = randomUUID();
    const raw = `BEGIN:VCARD\r\nVERSION:3.0\r\nUID:${objectId}\r\nFN:Synthetic Imported Person\r\nN:Person;Imported;;;\r\nEMAIL;TYPE=INTERNET:imported@example.invalid\r\nitem1.TEL;TYPE=VOICE:+12025550106\r\nitem1.X-ABLabel:Custom label\r\nX-TEAM:retained\r\nNOTE:Before edit\r\nEND:VCARD\r\n`;
    const imported = await engine.dav.objects.create(alice, book.id, objectId, { data: raw });
    assert.equal(imported.contact?.phones?.[0]?.label, "voice");
    assert.equal((await engine.dav.objects.get(alice, book.id, objectId)).data, raw);
    const before = (await engine.dav.objects.list(alice, book.id)).state;
    const { contact } = contactChanges(
      {
        fullName: imported.contact?.fullName,
        givenName: imported.contact?.givenName ?? "",
        familyName: imported.contact?.familyName ?? "",
        email: imported.contact?.emails?.[0]?.value ?? "",
        phone: imported.contact?.phones?.[0]?.value ?? "",
        note: "Updated note only",
      },
      imported.contact,
    );
    assert.deepEqual(contact, { note: "Updated note only" });
    const updated = await engine.dav.objects.update(alice, book.id, objectId, imported.etag, {
      contact,
    });
    const stored = await engine.dav.objects.get(alice, book.id, objectId);
    const lines = stored.data?.split(/\r?\n/) ?? [];
    const phone = lines.find((line) => /^item1\.TEL[;:]/i.test(line));
    assert(phone);
    assert.match(phone, /;TYPE=(?:"VOICE"|VOICE)(?:;|:)/i);
    assert(phone.endsWith(":+12025550106"));
    assert(lines.some((line) => /^item1\.X-ABLabel:Custom label$/i.test(line)));
    assert(lines.some((line) => /^X-TEAM:retained$/i.test(line)));
    assert.equal(stored.contact?.note, "Updated note only");
    await assert.rejects(
      engine.dav.objects.update(alice, book.id, objectId, imported.etag, {
        contact: { note: "stale" },
      }),
      (e) => e instanceof EngineError && e.code === "preconditionFailed",
    );
    assert.equal(
      (await engine.dav.objects.changes(alice, book.id, before)).changed[0]?.id,
      objectId,
    );
    await engine.management.collections.access.replace(
      tenant,
      book.id,
      principals[1].id,
      { read: true, modify: false },
      randomUUID(),
    );
    assert.equal(
      (await engine.dav.objects.get(bob, book.id, objectId)).contact?.note,
      "Updated note only",
    );
    await assert.rejects(
      engine.dav.objects.update(bob, book.id, objectId, updated.etag, {
        contact: { note: "denied" },
      }),
      (e) => e instanceof EngineError && e.status === 403,
    );
    const calendar = await engine.dav.collections.create(alice, randomUUID(), {
      kind: "calendar",
      name: "Synthetic calendar",
      timeZone: "Asia/Kolkata",
    });
    const event = await engine.dav.objects.create(alice, calendar.id, randomUUID(), {
      event: {
        title: "Synthetic all-day",
        allDay: true,
        start: "2026-12-23",
        end: "2026-12-24",
        timeZone: "Asia/Kolkata",
        recurrenceRule: null,
      },
    });
    assert.equal(event.event?.start, "2026-12-23");
    assert.equal(event.event?.end, "2026-12-24");
    const window = await engine.dav.objects.list(alice, calendar.id, {
      start: "2026-12-22T00:00:00Z",
      end: "2026-12-25T00:00:00Z",
    });
    assert.equal(window.list[0]?.occurrences?.[0]?.dateStart, "2026-12-23");
    assert.equal(window.list[0]?.occurrences?.[0]?.dateEnd, "2026-12-24");
    const deleted = await engine.dav.objects.remove(alice, book.id, objectId, updated.etag);
    assert(deleted.deleted);
    await assert.rejects(
      engine.dav.objects.get(alice, book.id, objectId),
      (e) => e instanceof EngineError && e.status === 404,
    );
    await engine.management.members.set(tenant, principals[1].id, false, randomUUID());
    await engine.management.members.set(tenant, principals[1].id, true, randomUUID());
    assert.equal((await engine.dav.collections.list(bob)).list.length, 0);
  } finally {
    await engine.management.tenants.upsert(
      suffix,
      { displayName: "Synthetic PIM integration", active: false },
      randomUUID(),
    );
  }
});
