import assert from "node:assert/strict";
import test from "node:test";
import { requestCapabilities } from "../src/capabilities";
import {
  JMAP_CORE,
  JMAP_MAIL,
  JMAP_PREVIEW,
  JMAP_SUBMISSION,
  type JmapSession,
  type MethodCall,
} from "../src/types";
const session = (capabilities: JmapSession["capabilities"]) => ({ capabilities }) as JmapSession;
const call = (name: string): MethodCall => [name, {}, name];
const unsupported = () => Error("unsupportedCapability");
test("mixed standard mail, submission and vendor calls declare every required capability", () => {
  assert.deepEqual(
    requestCapabilities(
      session({
        [JMAP_CORE]: {},
        [JMAP_MAIL]: {},
        [JMAP_SUBMISSION]: {},
        [JMAP_PREVIEW]: { supportedMethods: ["Email/prepareReply"] },
      }),
      [
        call("Email/get"),
        call("Identity/get"),
        call("EmailSubmission/set"),
        call("Email/prepareReply"),
        call("Thread/get"),
      ],
      unsupported,
    ),
    [JMAP_CORE, JMAP_MAIL, JMAP_SUBMISSION, JMAP_PREVIEW],
  );
});
test("mail alone does not advertise sending or arbitrary extensions", () => {
  for (const name of [
    "Identity/get",
    "EmailSubmission/set",
    "Email/prepareReply",
    "Email/notAMethod",
  ]) {
    assert.throws(
      () =>
        requestCapabilities(
          session({ [JMAP_CORE]: {}, [JMAP_MAIL]: {} }),
          [call(name)],
          unsupported,
        ),
      /unsupportedCapability/,
    );
  }
});
test("preview-only calls remain supported while Core echo needs only Core", () => {
  const value = session({
    [JMAP_CORE]: {},
    [JMAP_PREVIEW]: { supportedMethods: ["Email/get", "Identity/get"] },
  });
  assert.deepEqual(
    requestCapabilities(value, [call("Email/get"), call("Identity/get")], unsupported),
    [JMAP_CORE, JMAP_PREVIEW],
  );
  assert.deepEqual(requestCapabilities(value, [call("Core/echo")], unsupported), [JMAP_CORE]);
  assert.throws(
    () => requestCapabilities(session({}), [call("Core/echo")], unsupported),
    /unsupportedCapability/,
  );
});
