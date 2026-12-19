import { EngineError, type Identity } from "@kurrier/engine";
import { z } from "zod";
const snapshots = z
  .array(z.object({ id: z.uuid(), email: z.email(), name: z.string().max(512) }))
  .max(100);
// Current identities authorize the operation; the original snapshot supplies
// immutable request bytes so management renames cannot silently alter a retry.
export function draftIdentity(
  snapshot: Identity[],
  current: Identity[],
  selected: string,
): Identity {
  const original = snapshots.parse(snapshot).find((identity) => identity.id === selected);
  if (!original || !current.some((identity) => identity.id === selected))
    throw new EngineError("forbidden", 403);
  return original;
}
