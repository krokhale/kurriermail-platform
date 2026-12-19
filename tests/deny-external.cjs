// Only test-owned loopback services may receive application network connections.
const net = require("node:net");
const path = require("node:path");
const { syncBuiltinESMExports } = require("node:module");
const allowed = new Set((process.env.KURRIER_E2E_PORTS || "").split(","));
// Turbopack's generated PostCSS/loader workers receive their own loopback IPC
// port as argv[2]. Only these known compiler entry points may use that port.
const entry = path.resolve(process.argv[1] || ".");
const buildRoot = path.resolve(__dirname, "../apps/web/.next");
if (
  entry.startsWith(`${buildRoot}${path.sep}`) &&
  /[/\\]build[/\\]chunks[/\\]pool_entry-.*transforms_(?:postcss|webpack-loaders)_.*\.js$/.test(
    entry,
  ) &&
  /^\d+$/.test(process.argv[2] || "")
) {
  allowed.add(process.argv[2]);
}
const original = net.Socket.prototype.connect;
net.Socket.prototype.connect = function (...args) {
  const normalized = Array.isArray(args[0]) ? args[0] : net._normalizeArgs(args);
  const options = normalized[0];
  if (
    !options ||
    !["127.0.0.1", "localhost", "::1"].includes(options.host || "localhost") ||
    !allowed.has(String(options.port))
  ) {
    throw new Error("E2E blocked a connection outside test-owned loopback services");
  }
  return original.apply(this, args);
};
syncBuiltinESMExports();
