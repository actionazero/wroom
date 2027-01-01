// Deterministic local Ollama-compatible mock used by the real Tauri WebDriver E2E suite.
// First turn requests the sensitive `run_shell` tool (approval dialog), second turn answers.
import http from "node:http";

export function startMockLlm(port = 0) {
  const seen = [];
  const server = http.createServer((req, res) => {
    let raw = "";
    req.on("data", (c) => (raw += c));
    req.on("end", () => {
      const url = new URL(req.url, `http://127.0.0.1:${port}`);
      if (req.method === "GET" && url.pathname === "/api/tags") {
        res.writeHead(200, { "Content-Type": "application/json" });
        res.end(JSON.stringify({ models: [{ name: "mock", model: "mock", size: 1 }] }));
        return;
      }
      if (req.method === "POST" && url.pathname === "/api/chat") {
        let body = {};
        try { body = JSON.parse(raw || "{}"); } catch { /* empty */ }
        const messages = Array.isArray(body.messages) ? body.messages : [];
        const hasToolResult = messages.some((m) => m && m.role === "tool");
        const hasTools = Array.isArray(body.tools) && body.tools.length > 0;
        seen.push({
          hasToolResult,
          hasTools,
          count: messages.length,
          messages: messages.map((m) => ({
            role: m && m.role,
            content: typeof m?.content === "string" ? m.content : JSON.stringify(m?.content ?? ""),
          })),
        });
        res.writeHead(200, { "Content-Type": "application/x-ndjson", "Cache-Control": "no-cache" });
        const lines = [];
        if (!hasToolResult && hasTools) {
          lines.push({ message: { role: "assistant", content: "", tool_calls: [{ function: { name: "run_shell", arguments: { command: "echo tauri-e2e" } } }] }, done: false });
        } else if (!hasToolResult) {
          lines.push({ message: { role: "assistant", content: "Réponse chat E2E." }, done: false });
        } else {
          lines.push({ message: { role: "assistant", content: "Tauri E2E " }, done: false });
          lines.push({ message: { role: "assistant", content: "terminé." }, done: false });
        }
        lines.push({ message: { role: "assistant", content: "" }, done: true });
        for (const line of lines) res.write(JSON.stringify(line) + "\n");
        res.end();
        return;
      }
      res.writeHead(404, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ error: "not found" }));
    });
  });
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, "127.0.0.1", () => {
      const actualPort = server.address().port;
      resolve({ server, seen, port: actualPort, url: `http://127.0.0.1:${actualPort}`, close: () => new Promise((r) => server.close(r)) });
    });
  });
}
