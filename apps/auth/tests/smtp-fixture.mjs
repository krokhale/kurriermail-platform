// Test-owned SMTP boundary. It never relays or delivers mail.

import { appendFile, readFile } from "node:fs/promises";
import net from "node:net";
import tls from "node:tls";

export async function smtpFixture({ port = 0, key, cert, username, password, file, failure }) {
  const sockets = new Set(),
    messages = [];
  const context = tls.createSecureContext({ key, cert });
  const mode = async () => (failure ? readFile(failure, "utf8").catch(() => "") : "");
  function attach(socket, secure = false) {
    sockets.add(socket);
    socket.setEncoding("utf8");
    socket.on("error", () => {});
    socket.on("close", () => sockets.delete(socket));
    let buffer = "",
      data = null,
      authenticated = false,
      to = [];
    let chain = Promise.resolve();
    const send = (text) => socket.write(`${text}\r\n`);
    const line = async (value) => {
      if (data !== null) {
        if (value !== ".") {
          data.push(value.replace(/^\.\./, "."));
          return;
        }
        const raw = data.join("\r\n");
        data = null;
        if ((await mode()).trim() === "reject-data") {
          send("451 Temporary synthetic failure");
          return;
        }
        const record = { to, raw };
        messages.push(record);
        if (file)
          await appendFile(file, `${JSON.stringify(record)}\n`, {
            mode: 0o600,
          });
        send("250 Accepted by isolated fixture");
        return;
      }
      const [verb, ...rest] = value.split(" ");
      const argument = rest.join(" ");
      switch (verb.toUpperCase()) {
        case "EHLO":
          send("250-owned.smtp\r\n250-STARTTLS\r\n250 AUTH PLAIN");
          break;
        case "HELO":
          send("250 owned.smtp");
          break;
        case "STARTTLS":
          send("220 Start TLS");
          socket.removeAllListeners("data");
          attach(
            new tls.TLSSocket(socket, {
              isServer: true,
              secureContext: context,
            }),
            true,
          );
          break;
        case "AUTH": {
          const decoded = Buffer.from(argument.split(" ")[1] ?? "", "base64")
            .toString()
            .split("\0");
          authenticated =
            secure &&
            decoded[1] === username &&
            decoded[2] === password &&
            (await mode()).trim() !== "reject-auth";
          send(authenticated ? "235 Authenticated" : "535 Authentication rejected");
          break;
        }
        case "MAIL":
          to = [];
          send(authenticated ? "250 Sender accepted" : "530 Authenticate first");
          break;
        case "RCPT":
          to.push(argument);
          send(authenticated ? "250 Recipient accepted" : "530 Authenticate first");
          break;
        case "DATA":
          if (authenticated) {
            data = [];
            send("354 End with dot");
          } else send("530 Authenticate first");
          break;
        case "RSET":
          data = null;
          to = [];
          send("250 Reset");
          break;
        case "NOOP":
          send("250 OK");
          break;
        case "QUIT":
          send("221 Bye");
          socket.end();
          break;
        default:
          send("500 Unsupported fixture command");
      }
    };
    socket.on("data", (chunk) => {
      buffer += chunk;
      if (buffer.length > 131072) {
        socket.destroy();
        return;
      }
      let i = buffer.indexOf("\r\n");
      while (i >= 0) {
        const value = buffer.slice(0, i);
        buffer = buffer.slice(i + 2);
        chain = chain.then(() => line(value)).catch(() => socket.destroy());
        i = buffer.indexOf("\r\n");
      }
    });
    if (!secure) send("220 owned.smtp");
  }
  const server = net.createServer((socket) => attach(socket));
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, "127.0.0.1", resolve);
  });
  return {
    port: server.address().port,
    messages,
    close: async () => {
      for (const socket of sockets) socket.destroy();
      await new Promise((resolve) => server.close(resolve));
    },
  };
}
