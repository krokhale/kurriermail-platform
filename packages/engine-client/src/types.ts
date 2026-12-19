export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
export type Actor = { authIssuer: string; authSubject: string; tenantId: string };
export type Grant = { read: boolean; modify: boolean; sendAsAddressIds: string[] };
export type PageOptions = { limit?: number; cursor?: string };
export type Protocol = "imap" | "smtp" | "dav";
export type Resource = { id: string; [key: string]: unknown };
export type Mutation<T = Resource> = { operationId: string; resource: T };
export type ResourcePage<T = Resource> = { list: T[]; nextCursor: string | null };
export type JmapAccount = {
  name: string;
  isPersonal: boolean;
  isReadOnly: boolean;
  accountCapabilities: Record<string, unknown>;
};
export type JmapSession = {
  capabilities: Record<string, unknown>;
  accounts: Record<string, JmapAccount>;
  primaryAccounts: Record<string, string>;
  username: string;
  apiUrl: string;
  downloadUrl: string;
  uploadUrl: string;
  eventSourceUrl: string;
  state: string;
};
export type MethodCall = [name: string, arguments_: Record<string, Json>, callId: string];
export type CallOptions = { createdIds?: Record<string, string> };
export type JmapResponse = {
  methodResponses: MethodCall[];
  sessionState: string;
  createdIds?: Record<string, string>;
};
export const JMAP_CORE = "urn:ietf:params:jmap:core";
export const JMAP_MAIL = "urn:ietf:params:jmap:mail";
export const JMAP_SUBMISSION = "urn:ietf:params:jmap:submission";
export const JMAP_VACATION = "urn:ietf:params:jmap:vacationresponse";
export const JMAP_PREVIEW = "urn:kurriermail:params:jmap:mail-preview";
export {
  deliverySchema,
  deliveryProgressSchema,
  deliveryPending,
  type Delivery,
  type DeliveryProgress,
} from "./delivery";
