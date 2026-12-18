import { setTimeout } from "node:timers/promises";
import { closeProductDatabase } from "../lib/helpers/database";
import { reconcilePending } from "../lib/helpers/engine/reconcile";

let stopping = false;
process.once("SIGTERM", () => {
  stopping = true;
});
process.once("SIGINT", () => {
  stopping = true;
});
while (!stopping) {
  try {
    await reconcilePending();
  } catch {
    console.warn("Product operation reconciliation unavailable; retrying.");
  }
  await setTimeout(1000);
}
await closeProductDatabase();
