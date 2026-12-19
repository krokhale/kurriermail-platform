import type { Instrumentation } from "next";
export async function register() {
  if (process.env.NEXT_RUNTIME === "nodejs")
    (await import("./lib/helpers/logging/server")).registerWebLogging();
}
export const onRequestError: Instrumentation.onRequestError = async (...args) => {
  if (process.env.NEXT_RUNTIME === "nodejs")
    await (await import("./lib/helpers/logging/server")).onRequestError(...args);
};
