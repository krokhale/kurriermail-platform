import "server-only";
import { AsyncResource } from "node:async_hooks";
import { createNextErrorHandler, defineEvents, observeOperation } from "@betalab/logging/node";
import { createServiceLogging } from "@kurrier/logging/node";
import type { Instrumentation } from "next";
import { z } from "zod";

const host = globalThis as typeof globalThis & {
  kurriermailLogging?: ReturnType<typeof createServiceLogging> | null;
};
export function webLogging() {
  if (host.kurriermailLogging === undefined) {
    try {
      host.kurriermailLogging = createServiceLogging("web");
    } catch {
      host.kurriermailLogging = null;
      console.warn("Kurriermail operational logging unavailable; check server configuration.");
    }
  }
  return host.kurriermailLogging;
}
export function registerWebLogging() {
  const runtime = webLogging();
  if (!runtime) return;
  const close = () => {
    void runtime.close({ timeoutMs: 200 });
  };
  process.once("beforeExit", close);
}
const scope = new AsyncResource("kurriermail-web-logging");
export const onRequestError: Instrumentation.onRequestError = async (error, request, context) => {
  const runtime = webLogging();
  if (!runtime) return;
  await scope.runInAsyncScope(async () => {
    try {
      createNextErrorHandler(runtime)(error, request, context);
      await runtime.flush({ timeoutMs: 200 });
    } catch {
      /* Preserve the framework response during diagnostic failure. */
    }
  });
};
export { defineEvents, observeOperation, z };
