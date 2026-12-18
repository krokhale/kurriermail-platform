import { lstatSync, readFileSync } from "node:fs";
import { isAbsolute } from "node:path";
import { isLocale, type Locale } from "@kurrier/ui/locales";
import { ThemeModeSchema, ThemeNameSchema } from "@kurrier/ui/themes";
import { z } from "zod";
import bundled from "./kurrier-mail.json" with { type: "json" };

const link = z
  .string()
  .max(2048)
  .refine((value) => {
    try {
      const url = new URL(value);
      return (
        !url.username &&
        !url.password &&
        !url.hash &&
        (url.protocol === "https:" ||
          (url.protocol === "http:" && ["127.0.0.1", "localhost"].includes(url.hostname)))
      );
    } catch {
      return false;
    }
  }, "Expected a fixed HTTPS URL");
export const PresentationSchema = z
  .object({
    version: z.literal(1),
    brand: z
      .object({
        name: z.string().trim().min(1).max(80),
        logo: z.literal("kurrier"),
      })
      .strict(),
    layout: z.literal("kurrier"),
    theme: ThemeNameSchema,
    mode: ThemeModeSchema,
    defaultLocale: z.custom<Locale>(isLocale),
    links: z.object({ home: link, privacy: link, terms: link }).strict(),
  })
  .strict();
export type Presentation = z.infer<typeof PresentationSchema>;
export function loadPresentation(
  test: boolean,
  path = process.env.AUTH_UI_CONFIG_PATH,
): Presentation {
  let value: unknown = bundled;
  if (path) {
    if (!isAbsolute(path)) throw Error("Auth presentation path must be absolute");
    const file = lstatSync(path);
    if (!file.isFile() || file.isSymbolicLink() || file.size > 65536)
      throw Error("Invalid Auth presentation file");
    value = JSON.parse(readFileSync(path, "utf8"));
  }
  const result = PresentationSchema.safeParse(value);
  if (!result.success)
    throw Error(
      "Invalid Auth presentation fields: " +
        result.error.issues.map((issue) => issue.path.join(".")).join(", "),
    );
  if (
    !test &&
    Object.values(result.data.links).some((value) => new URL(value).protocol !== "https:")
  )
    throw Error("Auth presentation requires HTTPS links outside isolated tests");
  return result.data;
}
