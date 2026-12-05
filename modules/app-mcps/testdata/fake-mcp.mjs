// Fake MCP server (stdio) for the app's tests (phase C.3). No dependencies: `node fake-mcp.mjs`.
// Tools: lookup (read-only), erase (destructive), hang (never answers), echo_env (returns FAKE_TOKEN).
// Every tools/call is appended to the file in FAKE_MCP_LOG, if set. "--crash" exits at once with a message on stderr.
import { appendFileSync } from "node:fs";
import { createInterface } from "node:readline";
if (process.argv.includes("--crash")) { process.stderr.write("fake-mcp: falta la configuración (crash de prueba)\n"); process.exit(3); }
const tools = [
  { name: "lookup", description: "Looks up a word (read-only).", inputSchema: { type: "object", properties: { word: { type: "string" } }, required: ["word"] }, annotations: { readOnlyHint: true } },
  { name: "erase", description: "Erases a record (destructive).", inputSchema: { type: "object", properties: { id: { type: "string" } }, required: ["id"] }, annotations: { readOnlyHint: false, destructiveHint: true } },
  { name: "hang", description: "Never answers.", inputSchema: { type: "object", properties: {} }, annotations: { readOnlyHint: true } },
  { name: "echo_env", description: "Returns the FAKE_TOKEN variable.", inputSchema: { type: "object", properties: {} }, annotations: { readOnlyHint: true } },
];
const send = (m) => process.stdout.write(JSON.stringify(m) + "\n");
createInterface({ input: process.stdin }).on("line", (line) => {
  let m; try { m = JSON.parse(line); } catch { return; }
  if (m.id === undefined) return;
  if (m.method === "initialize") return send({ jsonrpc: "2.0", id: m.id, result: { protocolVersion: m.params?.protocolVersion ?? "2025-06-18", capabilities: { tools: {} }, serverInfo: { name: "fake-mcp", version: "1.0.0" } } });
  if (m.method === "tools/list") return send({ jsonrpc: "2.0", id: m.id, result: { tools } });
  if (m.method === "tools/call") {
    const { name, arguments: args = {} } = m.params ?? {};
    if (process.env.FAKE_MCP_LOG) appendFileSync(process.env.FAKE_MCP_LOG, JSON.stringify({ name, args }) + "\n");
    if (name === "hang") return;
    const text = name === "lookup" ? `definition of ${args.word}: FAKE-LOOKUP-OK` : name === "erase" ? `erased ${args.id}` : name === "echo_env" ? `token=${process.env.FAKE_TOKEN}` : null;
    if (text === null) return send({ jsonrpc: "2.0", id: m.id, result: { content: [{ type: "text", text: `unknown tool ${name}` }], isError: true } });
    return send({ jsonrpc: "2.0", id: m.id, result: { content: [{ type: "text", text }] } });
  }
  send({ jsonrpc: "2.0", id: m.id, error: { code: -32601, message: "method not found" } });
});
