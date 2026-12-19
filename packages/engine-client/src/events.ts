import { z } from "zod";

const stateChange = z.object({
  "@type": z.literal("StateChange"),
  changed: z.record(
    z.uuid(),
    z.object({
      Email: z.string().max(2048).optional(),
      Mailbox: z.string().max(2048).optional(),
      Thread: z.string().max(2048).optional(),
    }),
  ),
});
export type StateChange = z.infer<typeof stateChange>;

// Notifications are hints. The caller reconciles canonical state through JMAP;
// no event sequence or Last-Event-ID is treated as a durable mail cursor.
export async function* readStateChanges(body: ReadableStream<Uint8Array>) {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let pending = "";
  let event = "";
  let data: string[] = [];
  let eventSize = 0;
  try {
    while (true) {
      const chunk = await reader.read();
      if (chunk.done) break;
      pending += decoder.decode(chunk.value, { stream: true });
      let newline = pending.indexOf("\n");
      while (newline >= 0) {
        const line = pending.slice(0, newline).replace(/\r$/, "");
        pending = pending.slice(newline + 1);
        eventSize += line.length;
        if (eventSize > 65536) throw Error("Invalid event stream");
        if (!line) {
          if (event === "state") yield stateChange.parse(JSON.parse(data.join("\n")));
          event = "";
          data = [];
          eventSize = 0;
        } else if (line.startsWith("event:")) {
          event = line.slice(6).trimStart();
        } else if (line.startsWith("data:")) {
          data.push(line.slice(5).replace(/^ /, ""));
        }
        newline = pending.indexOf("\n");
      }
      if (pending.length + eventSize > 65536) throw Error("Invalid event stream");
    }
  } finally {
    await reader.cancel().catch(() => {});
    reader.releaseLock();
  }
}
