CREATE TABLE "auth"."ba_account" (
	"id" uuid PRIMARY KEY DEFAULT pg_catalog.gen_random_uuid() NOT NULL,
	"account_id" text NOT NULL,
	"provider_id" text NOT NULL,
	"user_id" uuid NOT NULL,
	"access_token" text,
	"refresh_token" text,
	"id_token" text,
	"access_token_expires_at" timestamp with time zone,
	"refresh_token_expires_at" timestamp with time zone,
	"scope" text,
	"password" text,
	"created_at" timestamp with time zone DEFAULT now() NOT NULL,
	"updated_at" timestamp with time zone NOT NULL
);
--> statement-breakpoint
CREATE TABLE "auth"."ba_jwks" (
	"id" uuid PRIMARY KEY DEFAULT pg_catalog.gen_random_uuid() NOT NULL,
	"public_key" text NOT NULL,
	"private_key" text NOT NULL,
	"created_at" timestamp with time zone NOT NULL,
	"expires_at" timestamp with time zone,
	"alg" text,
	"crv" text
);
--> statement-breakpoint
CREATE TABLE "auth"."ba_oauth_access_token" (
	"id" uuid PRIMARY KEY DEFAULT pg_catalog.gen_random_uuid() NOT NULL,
	"token" text NOT NULL,
	"client_id" text NOT NULL,
	"session_id" uuid,
	"user_id" uuid,
	"reference_id" text,
	"authorization_code_id" text,
	"resources" text[],
	"requested_user_info_claims" text[],
	"refresh_id" uuid,
	"expires_at" timestamp with time zone NOT NULL,
	"created_at" timestamp with time zone NOT NULL,
	"revoked" timestamp with time zone,
	"confirmation" jsonb,
	"scopes" text[] NOT NULL,
	CONSTRAINT "ba_oauth_access_token_token_unique" UNIQUE("token")
);
--> statement-breakpoint
CREATE TABLE "auth"."ba_oauth_client" (
	"id" uuid PRIMARY KEY DEFAULT pg_catalog.gen_random_uuid() NOT NULL,
	"client_id" text NOT NULL,
	"client_secret" text,
	"client_discovery_id" text,
	"disabled" boolean DEFAULT false,
	"skip_consent" boolean,
	"enable_end_session" boolean,
	"subject_type" text,
	"scopes" text[],
	"client_credentials_scopes" text[] DEFAULT '{}',
	"user_id" uuid,
	"created_at" timestamp with time zone,
	"updated_at" timestamp with time zone,
	"name" text,
	"uri" text,
	"icon" text,
	"contacts" text[],
	"tos" text,
	"policy" text,
	"software_id" text,
	"software_version" text,
	"software_statement" text,
	"redirect_uris" text[] NOT NULL,
	"post_logout_redirect_uris" text[],
	"backchannel_logout_uri" text,
	"backchannel_logout_session_required" boolean,
	"token_endpoint_auth_method" text,
	"application_type" text,
	"jwks" text,
	"jwks_uri" text,
	"grant_types" text[],
	"response_types" text[],
	"require_pkce" boolean,
	"dpop_bound_access_tokens" boolean DEFAULT false,
	"reference_id" text,
	"metadata" jsonb,
	CONSTRAINT "ba_oauth_client_client_id_unique" UNIQUE("client_id")
);
--> statement-breakpoint
CREATE TABLE "auth"."ba_oauth_client_assertion" (
	"id" uuid PRIMARY KEY DEFAULT pg_catalog.gen_random_uuid() NOT NULL,
	"expires_at" timestamp with time zone NOT NULL
);
--> statement-breakpoint
CREATE TABLE "auth"."ba_oauth_client_resource" (
	"id" uuid PRIMARY KEY DEFAULT pg_catalog.gen_random_uuid() NOT NULL,
	"client_id" text NOT NULL,
	"resource_id" text NOT NULL,
	"metadata" jsonb,
	"created_at" timestamp with time zone
);
--> statement-breakpoint
CREATE TABLE "auth"."ba_oauth_consent" (
	"id" uuid PRIMARY KEY DEFAULT pg_catalog.gen_random_uuid() NOT NULL,
	"client_id" text NOT NULL,
	"user_id" uuid,
	"reference_id" text,
	"resources" text[],
	"requested_user_info_claims" text[],
	"scopes" text[] NOT NULL,
	"created_at" timestamp with time zone NOT NULL,
	"updated_at" timestamp with time zone NOT NULL
);
--> statement-breakpoint
CREATE TABLE "auth"."ba_oauth_refresh_token" (
	"id" uuid PRIMARY KEY DEFAULT pg_catalog.gen_random_uuid() NOT NULL,
	"token" text NOT NULL,
	"client_id" text NOT NULL,
	"session_id" uuid,
	"user_id" uuid NOT NULL,
	"reference_id" text,
	"authorization_code_id" text,
	"resources" text[],
	"requested_user_info_claims" text[],
	"expires_at" timestamp with time zone NOT NULL,
	"created_at" timestamp with time zone NOT NULL,
	"revoked" timestamp with time zone,
	"rotated_at" timestamp with time zone,
	"rotation_replay_response" text,
	"rotation_replay_expires_at" timestamp with time zone,
	"auth_time" timestamp with time zone,
	"confirmation" jsonb,
	"scopes" text[] NOT NULL,
	CONSTRAINT "ba_oauth_refresh_token_token_unique" UNIQUE("token")
);
--> statement-breakpoint
CREATE TABLE "auth"."ba_oauth_resource" (
	"id" uuid PRIMARY KEY DEFAULT pg_catalog.gen_random_uuid() NOT NULL,
	"identifier" text NOT NULL,
	"name" text NOT NULL,
	"access_token_ttl" integer,
	"refresh_token_ttl" integer,
	"signing_algorithm" text,
	"signing_key_id" text,
	"allowed_scopes" text[],
	"custom_claims" jsonb,
	"dpop_bound_access_tokens_required" boolean DEFAULT false,
	"disabled" boolean DEFAULT false,
	"created_at" timestamp with time zone,
	"updated_at" timestamp with time zone,
	"policy_version" integer DEFAULT 1,
	"metadata" jsonb,
	CONSTRAINT "ba_oauth_resource_identifier_unique" UNIQUE("identifier")
);
--> statement-breakpoint
CREATE TABLE "auth"."ba_rate_limit" (
	"id" uuid PRIMARY KEY DEFAULT pg_catalog.gen_random_uuid() NOT NULL,
	"key" text NOT NULL,
	"count" integer NOT NULL,
	"last_request" bigint NOT NULL,
	CONSTRAINT "ba_rate_limit_key_unique" UNIQUE("key")
);
--> statement-breakpoint
CREATE TABLE "auth"."ba_session" (
	"id" uuid PRIMARY KEY DEFAULT pg_catalog.gen_random_uuid() NOT NULL,
	"expires_at" timestamp with time zone NOT NULL,
	"token" text NOT NULL,
	"created_at" timestamp with time zone DEFAULT now() NOT NULL,
	"updated_at" timestamp with time zone NOT NULL,
	"ip_address" text,
	"user_agent" text,
	"user_id" uuid NOT NULL,
	CONSTRAINT "ba_session_token_unique" UNIQUE("token")
);
--> statement-breakpoint
CREATE TABLE "auth"."ba_user" (
	"id" uuid PRIMARY KEY DEFAULT pg_catalog.gen_random_uuid() NOT NULL,
	"name" text NOT NULL,
	"email" text NOT NULL,
	"email_verified" boolean DEFAULT false NOT NULL,
	"image" text,
	"created_at" timestamp with time zone DEFAULT now() NOT NULL,
	"updated_at" timestamp with time zone DEFAULT now() NOT NULL,
	"enabled" boolean DEFAULT true NOT NULL,
	CONSTRAINT "ba_user_email_unique" UNIQUE("email")
);
--> statement-breakpoint
CREATE TABLE "auth"."ba_verification" (
	"id" uuid PRIMARY KEY DEFAULT pg_catalog.gen_random_uuid() NOT NULL,
	"identifier" text NOT NULL,
	"value" text NOT NULL,
	"expires_at" timestamp with time zone NOT NULL,
	"created_at" timestamp with time zone DEFAULT now() NOT NULL,
	"updated_at" timestamp with time zone DEFAULT now() NOT NULL
);
--> statement-breakpoint
ALTER TABLE "auth"."ba_account" ADD CONSTRAINT "ba_account_user_id_ba_user_id_fk" FOREIGN KEY ("user_id") REFERENCES "auth"."ba_user"("id") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "auth"."ba_oauth_access_token" ADD CONSTRAINT "ba_oauth_access_token_client_id_ba_oauth_client_client_id_fk" FOREIGN KEY ("client_id") REFERENCES "auth"."ba_oauth_client"("client_id") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "auth"."ba_oauth_access_token" ADD CONSTRAINT "ba_oauth_access_token_session_id_ba_session_id_fk" FOREIGN KEY ("session_id") REFERENCES "auth"."ba_session"("id") ON DELETE set null ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "auth"."ba_oauth_access_token" ADD CONSTRAINT "ba_oauth_access_token_user_id_ba_user_id_fk" FOREIGN KEY ("user_id") REFERENCES "auth"."ba_user"("id") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "auth"."ba_oauth_access_token" ADD CONSTRAINT "ba_oauth_access_token_refresh_id_ba_oauth_refresh_token_id_fk" FOREIGN KEY ("refresh_id") REFERENCES "auth"."ba_oauth_refresh_token"("id") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "auth"."ba_oauth_client" ADD CONSTRAINT "ba_oauth_client_user_id_ba_user_id_fk" FOREIGN KEY ("user_id") REFERENCES "auth"."ba_user"("id") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "auth"."ba_oauth_client_resource" ADD CONSTRAINT "ba_oauth_client_resource_client_id_ba_oauth_client_client_id_fk" FOREIGN KEY ("client_id") REFERENCES "auth"."ba_oauth_client"("client_id") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "auth"."ba_oauth_client_resource" ADD CONSTRAINT "ba_oauth_client_resource_resource_id_ba_oauth_resource_identifier_fk" FOREIGN KEY ("resource_id") REFERENCES "auth"."ba_oauth_resource"("identifier") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "auth"."ba_oauth_consent" ADD CONSTRAINT "ba_oauth_consent_client_id_ba_oauth_client_client_id_fk" FOREIGN KEY ("client_id") REFERENCES "auth"."ba_oauth_client"("client_id") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "auth"."ba_oauth_consent" ADD CONSTRAINT "ba_oauth_consent_user_id_ba_user_id_fk" FOREIGN KEY ("user_id") REFERENCES "auth"."ba_user"("id") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "auth"."ba_oauth_refresh_token" ADD CONSTRAINT "ba_oauth_refresh_token_client_id_ba_oauth_client_client_id_fk" FOREIGN KEY ("client_id") REFERENCES "auth"."ba_oauth_client"("client_id") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "auth"."ba_oauth_refresh_token" ADD CONSTRAINT "ba_oauth_refresh_token_session_id_ba_session_id_fk" FOREIGN KEY ("session_id") REFERENCES "auth"."ba_session"("id") ON DELETE set null ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "auth"."ba_oauth_refresh_token" ADD CONSTRAINT "ba_oauth_refresh_token_user_id_ba_user_id_fk" FOREIGN KEY ("user_id") REFERENCES "auth"."ba_user"("id") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "auth"."ba_session" ADD CONSTRAINT "ba_session_user_id_ba_user_id_fk" FOREIGN KEY ("user_id") REFERENCES "auth"."ba_user"("id") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
CREATE INDEX "baAccount_userId_idx" ON "auth"."ba_account" USING btree ("user_id");--> statement-breakpoint
CREATE UNIQUE INDEX "ba_account_identity_unique" ON "auth"."ba_account" USING btree ("provider_id","account_id");--> statement-breakpoint
CREATE INDEX "baOauthAccessToken_clientId_idx" ON "auth"."ba_oauth_access_token" USING btree ("client_id");--> statement-breakpoint
CREATE INDEX "baOauthAccessToken_sessionId_idx" ON "auth"."ba_oauth_access_token" USING btree ("session_id");--> statement-breakpoint
CREATE INDEX "baOauthAccessToken_userId_idx" ON "auth"."ba_oauth_access_token" USING btree ("user_id");--> statement-breakpoint
CREATE INDEX "baOauthAccessToken_authorizationCodeId_idx" ON "auth"."ba_oauth_access_token" USING btree ("authorization_code_id");--> statement-breakpoint
CREATE INDEX "baOauthAccessToken_refreshId_idx" ON "auth"."ba_oauth_access_token" USING btree ("refresh_id");--> statement-breakpoint
CREATE INDEX "baOauthClient_userId_idx" ON "auth"."ba_oauth_client" USING btree ("user_id");--> statement-breakpoint
CREATE UNIQUE INDEX "baOauthClientResource_clientId_resourceId_uidx" ON "auth"."ba_oauth_client_resource" USING btree ("client_id","resource_id");--> statement-breakpoint
CREATE INDEX "baOauthClientResource_clientId_idx" ON "auth"."ba_oauth_client_resource" USING btree ("client_id");--> statement-breakpoint
CREATE INDEX "baOauthClientResource_resourceId_idx" ON "auth"."ba_oauth_client_resource" USING btree ("resource_id");--> statement-breakpoint
CREATE INDEX "baOauthConsent_clientId_idx" ON "auth"."ba_oauth_consent" USING btree ("client_id");--> statement-breakpoint
CREATE INDEX "baOauthConsent_userId_idx" ON "auth"."ba_oauth_consent" USING btree ("user_id");--> statement-breakpoint
CREATE INDEX "baOauthRefreshToken_clientId_idx" ON "auth"."ba_oauth_refresh_token" USING btree ("client_id");--> statement-breakpoint
CREATE INDEX "baOauthRefreshToken_sessionId_idx" ON "auth"."ba_oauth_refresh_token" USING btree ("session_id");--> statement-breakpoint
CREATE INDEX "baOauthRefreshToken_userId_idx" ON "auth"."ba_oauth_refresh_token" USING btree ("user_id");--> statement-breakpoint
CREATE INDEX "baOauthRefreshToken_authorizationCodeId_idx" ON "auth"."ba_oauth_refresh_token" USING btree ("authorization_code_id");--> statement-breakpoint
CREATE INDEX "baSession_userId_idx" ON "auth"."ba_session" USING btree ("user_id");--> statement-breakpoint
CREATE INDEX "baVerification_identifier_idx" ON "auth"."ba_verification" USING btree ("identifier");