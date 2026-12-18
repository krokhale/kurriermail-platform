import path from "node:path";
import type { NextConfig } from "next";

const config: NextConfig = {
  output: "standalone",
  distDir: process.env.KURRIER_NEXT_DIST_DIR ?? ".next",
  outputFileTracingRoot: path.resolve(import.meta.dirname, "../.."),
  logging: {
    incomingRequests: { ignore: [/\/invitations\//, /\/api\/auth\//, /\/api\/workspaces\//] },
  },
  cacheComponents: true,
  partialPrefetching: true,
  transpilePackages: [
    "@kurrier/ui",
    "@kurrier/i18n",
    "@kurrier/db",
    "@kurrier/workspaces",
    "@kurrier/auth-client",
    "@kurrier/engine",
  ],
  experimental: { agentFeedback: false },
};
export default config;
