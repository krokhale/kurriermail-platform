import { appendFile, lstat, open } from "node:fs/promises";
import { dirname } from "node:path";
import type { AuthNotification } from "@kurrier/auth-core";
import { ZAuthEmail } from "@kurrier/auth-core/smtp";
import nodemailer from "nodemailer";
import type { Config } from "./config.js";
import { type Locale, message } from "./i18n.js";

const escapeHtml = (value: string) =>
  value.replace(/[&<>"']/g, (c) => {
    const entities: Record<string, string> = {
      "&": "&amp;",
      "<": "&lt;",
      ">": "&gt;",
      '"': "&quot;",
      "'": "&#39;",
    };
    return entities[c] ?? c;
  });

export async function notificationSender(config: Config, brand: string) {
  if (config.test) {
    const file = config.notificationsPath;
    if (file) {
      const parent = await lstat(dirname(file));
      if (!parent.isDirectory() || parent.mode & 0o077)
        throw new Error("Notification capture parent must be private");
      try {
        const handle = await open(file, "wx", 0o600);
        await handle.close();
      } catch (error) {
        if (!(error instanceof Error && "code" in error && error.code === "EEXIST"))
          throw new Error("Notification capture could not be opened");
      }
      const info = await lstat(file);
      if (!info.isFile() || info.mode & 0o077)
        throw new Error("Notification capture must be private");
    }
    return async (notification: AuthNotification, _language: Locale) => {
      if (!file) throw new Error("Auth notification capture is not configured");
      await appendFile(file, `${JSON.stringify(notification)}\n`, {
        mode: 0o600,
      });
    };
  }
  const smtp = config.smtp;
  if (!smtp) throw new Error("Production Auth requires SMTP delivery configuration");
  const transport = nodemailer.createTransport({
    host: smtp.AUTH_SMTP_HOST,
    port: smtp.AUTH_SMTP_PORT,
    secure: smtp.AUTH_SMTP_PORT === 465,
    requireTLS: true,
    tls: { minVersion: "TLSv1.2" },
    auth: { user: smtp.AUTH_SMTP_USERNAME, pass: smtp.AUTH_SMTP_PASSWORD },
    connectionTimeout: 10_000,
    greetingTimeout: 10_000,
    socketTimeout: 20_000,
    disableFileAccess: true,
    disableUrlAccess: true,
  });
  return async (notification: AuthNotification, language: Locale) => {
    const url = new URL(notification.url);
    if (
      !ZAuthEmail.safeParse(notification.to).success ||
      url.origin !== config.issuer ||
      url.username ||
      url.password ||
      url.protocol !== "https:"
    )
      throw new Error("Invalid Auth notification destination");
    const label = message(language, notification.purpose === "verify-email" ? "verify" : "reset");
    try {
      const result = await transport.sendMail({
        from: { name: brand, address: smtp.AUTH_SMTP_FROM },
        to: [{ address: notification.to }],
        subject: `${brand} — ${label}`,
        text: `${label}\n\n${url.href}\n`,
        html: `<!doctype html><html lang="${escapeHtml(language)}"><body><p>${escapeHtml(brand)}</p><h1>${escapeHtml(label)}</h1><p><a href="${escapeHtml(url.href)}">${escapeHtml(label)}</a></p></body></html>`,
      });
      if (result.rejected?.length || result.accepted?.length !== 1)
        throw new Error("SMTP did not accept the notification");
    } catch {
      throw new Error("Auth notification delivery failed");
    }
  };
}
