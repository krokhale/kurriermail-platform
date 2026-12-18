import { z } from "zod";

// MIME metadata is untrusted. Bound the tree before recursive schema parsing.
const treeBound = z.unknown().refine((value) => {
  const pending = [{ value, depth: 0 }];
  let remaining = 512;
  while (pending.length) {
    const item = pending.pop();
    if (!item) break;
    if (
      item.depth > 30 ||
      remaining-- <= 0 ||
      !item.value ||
      typeof item.value !== "object" ||
      Array.isArray(item.value)
    )
      return false;
    if ("subParts" in item.value && item.value.subParts !== null) {
      if (!Array.isArray(item.value.subParts) || item.value.subParts.length > remaining)
        return false;
      for (const child of item.value.subParts)
        pending.push({ value: child, depth: item.depth + 1 });
    }
  }
  return true;
});

export const mimeType = z
  .string()
  .max(255)
  .regex(/^[!#$%&'*+.^_`|~0-9A-Za-z-]+\/[!#$%&'*+.^_`|~0-9A-Za-z-]+$/);
export const partBlobId = z
  .string()
  .max(255)
  .regex(/^p_[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}_1(?:_[1-9][0-9]*){0,30}$/)
  .refine((value) =>
    value
      .split("_")
      .slice(2)
      .every((segment) => Number(segment) <= 512),
  );
export const downloadMetadata = z
  .object({
    name: z
      .string()
      .min(1)
      .refine(
        (value) =>
          Buffer.byteLength(value, "utf8") <= 255 &&
          !/[\\/]/.test(value) &&
          ![".", ".."].includes(value) &&
          Array.from(value).every(
            (char) =>
              char.charCodeAt(0) >= 32 && !(char.charCodeAt(0) >= 127 && char.charCodeAt(0) <= 159),
          ),
      ),
    type: mimeType,
  })
  .strict();

const header = z.object({ name: z.string(), value: z.string() });
const structure = z.object({
  partId: z.string().nullable(),
  blobId: partBlobId.nullable(),
  size: z.number().int().nonnegative(),
  name: z.string().nullable(),
  type: mimeType,
  charset: z.string().nullable(),
  disposition: z.string().nullable(),
  cid: z.string().nullable(),
  language: z.array(z.string()).nullable(),
  location: z.string().nullable(),
  headers: z.array(header).optional(),
  get subParts(): z.ZodNullable<z.ZodArray<typeof structure>> {
    return z.array(structure).nullable();
  },
});
export const bodyStructure = treeBound.pipe(structure);
export type EmailBodyPart = z.infer<typeof structure>;
export const structureProperties = [
  "partId",
  "blobId",
  "size",
  "name",
  "type",
  "charset",
  "disposition",
  "cid",
  "language",
  "location",
  "subParts",
];
