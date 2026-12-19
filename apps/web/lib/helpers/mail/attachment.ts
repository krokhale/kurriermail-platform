// Message filenames are metadata, never filesystem paths or response headers.
export function attachmentFilename(name: string | null | undefined) {
  const basename = name?.split(/[\\/]/).at(-1) ?? "";
  let safe = "";
  for (const char of basename) {
    if (char.charCodeAt(0) < 32 || (char.charCodeAt(0) >= 127 && char.charCodeAt(0) <= 159))
      continue;
    if (Buffer.byteLength(safe + char, "utf8") > 255) break;
    safe += char;
  }
  return !safe.trim() || safe === "." || safe === ".." ? "attachment" : safe;
}
