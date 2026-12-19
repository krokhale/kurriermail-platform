CREATE SCHEMA "auth";
--> statement-breakpoint
CREATE TABLE "auth"."artifacts" (
	"model" text NOT NULL,
	"id" text NOT NULL,
	"payload" text NOT NULL,
	"expires_at" timestamp with time zone,
	"consumed_at" timestamp with time zone,
	"grant_id" text,
	"uid" text,
	"user_code" text,
	CONSTRAINT "artifacts_model_id_pk" PRIMARY KEY("model","id")
);
--> statement-breakpoint
CREATE TABLE "auth"."clients" (
	"id" text PRIMARY KEY NOT NULL,
	"payload" text NOT NULL
);
--> statement-breakpoint
CREATE TABLE "auth"."security_events" (
	"id" uuid PRIMARY KEY NOT NULL,
	"event" text NOT NULL,
	"created_at" timestamp with time zone DEFAULT now() NOT NULL
);
--> statement-breakpoint
CREATE TABLE "auth"."service_identity" (
	"name" text PRIMARY KEY NOT NULL
);
--> statement-breakpoint
CREATE TABLE "auth"."rate_limits" (
	"key" text PRIMARY KEY NOT NULL,
	"window_start" integer NOT NULL,
	"count" integer NOT NULL
);
--> statement-breakpoint
CREATE TABLE "auth"."revocations" (
	"kind" text NOT NULL,
	"id" text NOT NULL,
	"expires_at" timestamp with time zone NOT NULL,
	CONSTRAINT "revocations_kind_id_pk" PRIMARY KEY("kind","id")
);
--> statement-breakpoint
CREATE TABLE "auth"."users" (
	"id" uuid PRIMARY KEY NOT NULL,
	"username" text NOT NULL,
	"password_hash" text NOT NULL,
	"enabled" boolean DEFAULT true NOT NULL,
	CONSTRAINT "users_username_unique" UNIQUE("username")
);
--> statement-breakpoint
CREATE INDEX "artifact_grant_idx" ON "auth"."artifacts" USING btree ("grant_id");--> statement-breakpoint
CREATE UNIQUE INDEX "artifact_uid_idx" ON "auth"."artifacts" USING btree ("model","uid");--> statement-breakpoint
CREATE UNIQUE INDEX "artifact_user_code_idx" ON "auth"."artifacts" USING btree ("model","user_code");
--> statement-breakpoint
INSERT INTO auth.service_identity(name) VALUES ('kurrier-auth');
