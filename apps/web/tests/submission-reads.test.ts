import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError } from "@kurrier/engine";
import { engineClient } from "../lib/helpers/engine/client";

test("real identity and submission read envelopes preserve states, filtered IDs and current grants without sending", async () => {
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname,
    "/kurriermail_product_test",
  );
  assert(
    ["127.0.0.1", "localhost"].includes(new URL(process.env.KURRIER_ENGINE_URL ?? "").hostname),
  );
  const engine = await engineClient(),
    key = randomUUID();
  const tenant = (
    await engine.management.tenants.upsert(
      key,
      { displayName: "Synthetic read SDK", active: true },
      randomUUID(),
    )
  ).resource.id;
  try {
    const issuer = process.env.KURRIER_AUTH_ISSUER;
    assert(issuer);
    const people = [];
    for (const name of ["alice", "bob"]) {
      const subject = `${name}-${key}`;
      const principal = (
        await engine.management.principals.upsert(
          subject,
          { authIssuer: issuer, authSubject: subject, active: true },
          randomUUID(),
        )
      ).resource.id;
      await engine.management.members.set(tenant, principal, true, randomUUID());
      people.push({
        principal,
        actor: { tenantId: tenant, authIssuer: issuer, authSubject: subject },
      });
    }
    const alice = people[0],
      bob = people[1];
    assert(alice && bob);
    const account = (
      await engine.management.accounts.upsert(
        tenant,
        "shared",
        { displayName: "Shared identities", active: true },
        randomUUID(),
      )
    ).resource.id;
    const addresses = [];
    for (const label of ["support", "help"])
      addresses.push(
        (
          await engine.management.addresses.upsert(
            tenant,
            label,
            { accountId: account, email: `${label}-${key}@example.invalid`, active: true },
            randomUUID(),
          )
        ).resource.id,
      );
    for (const person of [alice, bob])
      await engine.management.access.replace(
        tenant,
        account,
        person.principal,
        { read: true, modify: true, sendAsAddressIds: person === alice ? addresses : [] },
        randomUUID(),
      );
    const session = await engine.mail.session(alice.actor),
      peerSession = await engine.mail.session(bob.actor);
    const all = await engine.mail.getIdentities(alice.actor, session, account);
    assert.equal(all.accountId, account);
    assert.equal(all.list.length, 2);
    assert.deepEqual(all.notFound, []);
    assert.deepEqual(new Set(all.list.map((item) => item.id)), new Set(addresses));
    assert(
      all.list.every(
        (item) =>
          item.name === "Shared identities" &&
          item.mayDelete === false &&
          item.textSignature === "" &&
          item.htmlSignature === "",
      ),
    );
    const first = addresses[0],
      missing = randomUUID();
    assert(first);
    const selected = await engine.mail.getIdentities(alice.actor, session, account, [
      first,
      missing,
      first,
    ]);
    assert.equal(selected.state, all.state);
    assert.deepEqual(
      selected.list.map((item) => item.id),
      [first],
    );
    assert.deepEqual(selected.notFound, [missing]);
    const empty = await engine.mail.getIdentities(alice.actor, session, account, []);
    assert.equal(empty.state, all.state);
    assert.deepEqual(empty.list, []);
    assert.deepEqual(
      await engine.mail.identities(alice.actor, session, account),
      all.list.map(({ id, email, name }) => ({ id, email, name })),
    );
    assert.deepEqual((await engine.mail.getIdentities(bob.actor, peerSession, account)).list, []);
    const jobs = await engine.mail.getSubmissions(alice.actor, session, account);
    assert.deepEqual(jobs.list, []);
    assert.deepEqual(jobs.notFound, []);
    const missingJobs = await engine.mail.getSubmissions(bob.actor, peerSession, account, [
      missing,
      missing,
    ]);
    assert.equal(missingJobs.state, jobs.state);
    assert.deepEqual(missingJobs.notFound, [missing]);
    assert.deepEqual(missingJobs.list, []);
    assert.equal(
      (await engine.mail.getSubmissions(alice.actor, session, account, [])).state,
      jobs.state,
    );
    await assert.rejects(
      engine.mail.submission(alice.actor, session, account, missing),
      (error) => error instanceof EngineError && error.code === "notFound" && error.status === 404,
    );
    await engine.management.access.replace(
      tenant,
      account,
      alice.principal,
      { read: true, modify: true, sendAsAddressIds: [] },
      randomUUID(),
    );
    const revokedIdentity = await engine.mail.getIdentities(alice.actor, session, account, [first]);
    assert.notEqual(revokedIdentity.state, all.state);
    assert.deepEqual(revokedIdentity.list, []);
    assert.deepEqual(revokedIdentity.notFound, [first]);
    await engine.management.access.replace(
      tenant,
      account,
      bob.principal,
      { read: true, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    await assert.rejects(
      engine.mail.getIdentities(bob.actor, peerSession, account),
      (error) => error instanceof EngineError && error.code === "forbidden",
    );
    assert.equal(
      (await engine.mail.getSubmissions(bob.actor, peerSession, account)).state,
      jobs.state,
    );
    await engine.management.access.replace(
      tenant,
      account,
      alice.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    await assert.rejects(
      engine.mail.getSubmissions(alice.actor, session, account),
      (error) =>
        error instanceof EngineError && ["forbidden", "accountNotFound"].includes(error.code),
    );
    assert.equal(
      (await engine.mail.getSubmissions(bob.actor, peerSession, account)).state,
      jobs.state,
    );
  } finally {
    await engine.management.tenants.upsert(
      key,
      { displayName: "Synthetic read SDK", active: false },
      randomUUID(),
    );
  }
});
