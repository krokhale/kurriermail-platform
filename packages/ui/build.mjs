import { build } from "esbuild";
import { createHash } from "node:crypto";
import { copyFile, mkdir, readFile, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
await build({
  entryPoints: [
    "src/index.ts",
    "src/forms.ts",
    "src/mantine.ts",
    "src/provider.ts",
    "src/locales.ts",
    "src/themes.ts",
    "src/appearance.ts",
  ],
  outdir: "dist",
  bundle: true,
  packages: "external",
  format: "esm",
  platform: "neutral",
  target: "es2022",
});
const require = createRequire(import.meta.url);
const fontRoot = dirname(require.resolve("@fontsource-variable/plus-jakarta-sans/index.css"));
await mkdir("dist/assets", { recursive: true });
await copyFile(join(fontRoot, "LICENSE"), "dist/assets/plus-jakarta-sans-LICENSE.txt");
let fonts = await readFile(join(fontRoot, "index.css"), "utf8");
for (const match of fonts.matchAll(/url\(\.\/(files\/[^)]+)\)/g)) {
  const source = join(fontRoot, match[1]);
  const bytes = await readFile(source);
  const name = createHash("sha256").update(bytes).digest("hex").slice(0, 12) + ".woff2";
  await copyFile(source, join("dist/assets", name));
  fonts = fonts.replaceAll(match[0], `url("./assets/${name}")`);
}
const styles = await readFile("src/styles/ui.css", "utf8");
await writeFile("dist/styles.css", styles + "\n" + fonts);
