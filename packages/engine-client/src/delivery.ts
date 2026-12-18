// Client-safe delivery DTOs only. Signing, transport and provider configuration
// remain in the server-only SDK entry point.
import { z } from "zod";

const date = z.iso.datetime({ offset: true }).nullable();
const providerError = z
  .enum([
    "permissionRevoked",
    "senderUnavailable",
    "domainNotReady",
    "providerThrottled",
    "providerRejected",
    "providerUnavailable",
    "acceptanceUncertain",
    "recipientBounced",
    "recipientComplained",
    "deliveryDelayed",
    "internalFailure",
  ])
  .nullable();
const internal = z.object({
  transport: z.literal("internal"),
  status: z.enum(["queued", "delivered", "failed"]),
  errorCode: z.enum(["permissionRevoked", "recipientUnavailable"]).nullable(),
});
const recipient = z.object({
  smtpAcceptedAt: date,
  bouncedAt: date,
  complainedAt: date,
  delayedAt: date,
  rejectedAt: date,
  errorCode: providerError,
});
const ses = z.object({
  transport: z.literal("ses"),
  status: z.enum([
    "queued",
    "dispatching",
    "providerAccepted",
    "delivered",
    "deliveryIssue",
    "failed",
    "uncertain",
  ]),
  errorCode: providerError,
  providerMessageId: z.string().min(1).max(2048).nullable(),
  providerAcceptedAt: date,
  recipientResults: z
    .record(z.email(), recipient)
    .refine((items) => Object.keys(items).length >= 1 && Object.keys(items).length <= 50),
});
const progress = z.discriminatedUnion("transport", [
  internal,
  ses.pick({ transport: true, status: true, errorCode: true, recipientResults: true }),
]);
function unresolvedDelay(value: z.infer<typeof recipient>) {
  return (
    value.delayedAt !== null &&
    (value.smtpAcceptedAt === null ||
      Date.parse(value.delayedAt) > Date.parse(value.smtpAcceptedAt))
  );
}
function consistentDelivery(value: z.infer<typeof progress>) {
  if (value.transport !== "ses" || value.status !== "delivered") return true;
  return Object.values(value.recipientResults).every(
    (recipient) =>
      recipient.smtpAcceptedAt !== null &&
      recipient.bouncedAt === null &&
      recipient.complainedAt === null &&
      !unresolvedDelay(recipient) &&
      recipient.rejectedAt === null,
  );
}
export const deliverySchema = z
  .discriminatedUnion("transport", [internal, ses])
  .refine(consistentDelivery, "Delivery status contradicts recipient facts");
export type Delivery = z.infer<typeof deliverySchema>;
export const deliveryProgressSchema = progress.refine(
  consistentDelivery,
  "Delivery status contradicts recipient facts",
);
export type DeliveryProgress = z.infer<typeof deliveryProgressSchema>;

// Polling only reconciles facts. It never submits or retries a message.
export function deliveryPending(delivery: DeliveryProgress): boolean {
  if (delivery.transport === "internal") return delivery.status === "queued";
  if (["queued", "dispatching", "providerAccepted", "uncertain"].includes(delivery.status))
    return true;
  return (
    delivery.status === "deliveryIssue" &&
    Object.values(delivery.recipientResults).some(
      (recipient) =>
        (!recipient.smtpAcceptedAt || unresolvedDelay(recipient)) &&
        !recipient.bouncedAt &&
        !recipient.complainedAt &&
        !recipient.rejectedAt,
    )
  );
}
