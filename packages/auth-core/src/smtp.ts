import { z } from "zod";

export const ZAuthEmail = z.email();

// Standalone Auth delivery; shared with the release preflight.
export const ZAuthSmtpConfig = z.object({
  AUTH_SMTP_HOST: z
    .string()
    .min(1)
    .max(253)
    .regex(/^[a-zA-Z0-9.-]+$/),
  AUTH_SMTP_PORT: z.coerce.number().int().min(1).max(65535).default(587),
  AUTH_SMTP_USERNAME: z.string().min(1).max(320),
  AUTH_SMTP_PASSWORD: z.string().min(1),
  AUTH_SMTP_FROM: ZAuthEmail,
});
