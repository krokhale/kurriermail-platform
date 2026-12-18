import { spawnSync } from "node:child_process";
import { cp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import tailwind from "@tailwindcss/postcss";
import { build } from "esbuild";
import postcss from "postcss";

const root = fileURLToPath(new URL("../", import.meta.url));
function command(args) {
  const result = spawnSync("pnpm", args, { cwd: root, stdio: "inherit" });
  if (result.status !== 0) process.exit(result.status ?? 1);
}
command(["--filter", "@kurrier/auth-core", "build"]);
await rm(join(root, "dist"), { recursive: true, force: true });
command(["exec", "tsc", "-p", "tsconfig.json"]);
const require = createRequire(import.meta.url);
// Native Node cannot strip workspace TypeScript once pnpm places it under node_modules.
await build({
  entryPoints: [join(root, "dist/config.js"), join(root, "dist/notifications.js")],
  outdir: join(root, "dist"),
  allowOverwrite: true,
  bundle: true,
  packages: "external",
  alias: { "@kurrier/auth-core/smtp": require.resolve("@kurrier/auth-core/smtp") },
  external: ["./i18n.js"],
  platform: "node",
  format: "esm",
  target: "node24",
});

const style = require.resolve("@kurrier/ui/styles.css");
const assets = join(root, "dist/assets");
await mkdir(assets, { recursive: true });
const css = await postcss([
  tailwind({ base: fileURLToPath(new URL("../../../", import.meta.url)) }),
]).process(await readFile(style, "utf8"), {
  from: style,
  to: join(assets, "style.css"),
});
await writeFile(join(assets, "style.css"), css.css);
await cp(join(dirname(style), "assets"), assets, { recursive: true });
await build({
  entryPoints: [join(root, "src/ui/provider.ts")],
  outfile: join(assets, "provider.js"),
  bundle: true,
  format: "iife",
  platform: "browser",
  target: "es2022",
  minify: true,
});
await build({
  entryPoints: [join(root, "src/ui/appearance.ts")],
  outfile: join(assets, "appearance.js"),
  bundle: true,
  format: "iife",
  platform: "browser",
  target: "es2022",
  minify: true,
});
console.log("Auth runtime and same-origin UI assets built.");
