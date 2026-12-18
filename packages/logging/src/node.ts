import { createLogging, identitySchema } from "@betalab/logging/node";

// Transport activation is host-owned. Initial adoption is structured stdout only.
export function createServiceLogging(service: "web" | "auth") {
  const environment = process.env.NODE_ENV ?? "development";
  return createLogging(
    identitySchema.parse({
      project: `kurriermail-${environment}`,
      service,
      environment,
      release: process.env.KURRIER_LOG_RELEASE ?? "unversioned",
    }),
  );
}
