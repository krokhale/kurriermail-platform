import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { readStateChanges } from "../src/events";

const bytes = new TextEncoder();
function stream(chunks: string[]) {
  return new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(bytes.encode(chunk));
      controller.close();
    },
  });
}
test("state hints survive arbitrary chunk boundaries, CRLF and pings without inventing durable cursors", async () => {
  const change = {
    "@type": "StateChange",
    changed: { [randomUUID()]: { Email: "opaque:3", Mailbox: "opaque:2", Thread: "opaque:4" } },
  };
  const value = `event: ping\r\ndata: {"interval":30}\r\n\r\nevent: state\r\ndata: ${JSON.stringify(change)}\r\n\r\n`;
  const chunks = Array.from(value);
  const results = [];
  for await (const state of readStateChanges(stream(chunks))) results.push(state);
  assert.deepEqual(results, [change]);
});
test("oversized and invalid state events fail closed", async () => {
  await assert.rejects(async () => {
    for await (const _ of readStateChanges(stream([`data: ${"x".repeat(65537)}`]))) {
    }
  });
  await assert.rejects(async () => {
    for await (const _ of readStateChanges(
      stream(['event: state\ndata: {"@type":"StateChange","changed":{"invalid-id":{}}}\n\n']),
    )) {
    }
  });
});
