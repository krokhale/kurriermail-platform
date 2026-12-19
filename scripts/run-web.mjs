import { spawn } from "node:child_process";

const child = spawn("pnpm", ["--filter", "@kurrier/web", "dev"], {
  stdio: "inherit",
  env: process.env,
});
for (const signal of ["SIGTERM", "SIGINT"]) process.once(signal, () => child.kill(signal));
child.once("exit", (code) => process.exit(code ?? 1));
