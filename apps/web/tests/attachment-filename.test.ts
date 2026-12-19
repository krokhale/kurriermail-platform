import assert from "node:assert/strict";
import test from "node:test";
import { attachmentFilename } from "../lib/helpers/mail/attachment";

test("download filenames preserve Unicode basenames without paths, controls or partial code points", () => {
  assert.equal(attachmentFilename("notes café.bin"), "notes café.bin");
  assert.equal(attachmentFilename("../folder/notes.bin"), "notes.bin");
  assert.equal(attachmentFilename("C:\\folder\\notes.bin"), "notes.bin");
  assert.equal(attachmentFilename("notes\r\n\0\u0085.bin"), "notes.bin");
  for (const value of [null, undefined, "", ".", "..", "folder/"])
    assert.equal(attachmentFilename(value), "attachment");
  const long = attachmentFilename("📬".repeat(100));
  assert.equal(Buffer.byteLength(long, "utf8"), 252);
  assert.equal(long.includes("\uFFFD"), false);
});
