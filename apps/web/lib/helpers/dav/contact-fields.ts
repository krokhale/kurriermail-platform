import { type Contact, type DavObject, EngineError } from "@kurrier/engine";
import { z } from "zod";

const fieldsSchema = z.object({
  fullName: z.string().max(32768),
  givenName: z.string().max(32768),
  familyName: z.string().max(32768),
  email: z.string().max(1024),
  phone: z.string().max(1024),
  note: z.string().max(32768),
});
export function contactChanges(input: unknown, old?: DavObject["contact"]) {
  const fields = fieldsSchema.parse(input);
  const contact: Partial<Contact> = {};
  for (const name of ["fullName", "givenName", "familyName", "note"] as const) {
    if (!old || fields[name] !== (old[name] ?? "")) {
      contact[name] =
        name === "fullName"
          ? z.string().trim().min(1).max(300).parse(fields[name])
          : z
              .string()
              .max(name === "note" ? 8192 : 200)
              .parse(fields[name]);
    }
  }
  for (const [field, name, fallback] of [
    ["email", "emails", "work"],
    ["phone", "phones", "mobile"],
  ] as const) {
    if (!old || fields[field] !== (old[name]?.[0]?.value ?? "")) {
      if (field === "email" && fields[field]) z.email().parse(fields[field]);
      if (field === "phone") z.string().max(100).parse(fields[field]);
      const label = z.enum(["home", "work", "other", "mobile"]).optional();
      const previous = old?.[name] ?? [];
      if (previous.some((value) => !label.safeParse(value.label).success))
        throw new EngineError("unsupportedEdit", 409);
      contact[name] = [
        ...(fields[field]
          ? [{ value: fields[field], label: label.parse(previous[0]?.label) ?? fallback }]
          : []),
        ...previous
          .slice(1)
          .map((value) => ({ value: value.value, label: label.parse(value.label) })),
      ];
    }
  }
  return { contact, fields };
}
