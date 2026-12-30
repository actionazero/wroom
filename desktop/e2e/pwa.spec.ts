import { test, expect } from "@playwright/test";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

// The PWA is embedded in the Rust API server; serve the exact source HTML through Playwright
// routing so the real page JavaScript is exercised in Chromium against mocked /v1 endpoints.
const rustSource = readFileSync(fileURLToPath(new URL("../src-tauri/src/api_server.rs", import.meta.url)), "utf8");
if (!rustSource.includes("action: 'approve'") || !rustSource.includes("postMessage({ type: 'approval'")) {
  throw new Error("Le service worker PWA doit gérer les actions d'approbation push");
}
const pwaMatch = rustSource.match(/const PWA_HTML: &str = r##"([\s\S]*?)"##;/);
if (!pwaMatch) throw new Error("PWA_HTML introuvable dans api_server.rs");
const pwaHtml = pwaMatch[1]!;
const png = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
  "base64",
);

test.describe("PWA mobile", () => {
  test("connexion, approbation distante, exécution agent et vue navigateur en direct", async ({ page }) => {
    let approvals = [{ id: "apr_pwa_1", tool: "run_shell", arguments: { command: "ls" } }];
    const requests: { method: string; url: string; body?: string }[] = [];
    let runPolls = 0;
    let allowBody: { allow?: boolean } | null = null;

    await page.route("**/app", (route) =>
      route.fulfill({ status: 200, contentType: "text/html; charset=utf-8", body: pwaHtml }),
    );
    await page.route("**/app/sw.js", (route) =>
      route.fulfill({ status: 200, contentType: "application/javascript", body: "self.addEventListener('install',()=>self.skipWaiting());" }),
    );
    await page.route("**/app/manifest.webmanifest", (route) =>
      route.fulfill({
        status: 200,
        contentType: "application/manifest+json",
        body: JSON.stringify({ name: "Wroom", short_name: "Wroom", start_url: "/app", display: "standalone" }),
      }),
    );
    await page.route("**/app/icon.png", (route) =>
      route.fulfill({ status: 200, contentType: "image/png", body: png }),
    );
    await page.route("**/v1/**", async (route) => {
      const req = route.request();
      const url = new URL(req.url());
      const path = url.pathname;
      const method = req.method();
      const body = req.postData();
      requests.push({ method, url: path + url.search, body: body ?? undefined });
      const json = (data: unknown) =>
        route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(data) });

      if (path === "/v1/agent/approvals" && method === "GET") {
        return json({ items: approvals });
      }
      if (path.startsWith("/v1/agent/approvals/") && method === "POST") {
        allowBody = JSON.parse(body || "{}");
        const id = decodeURIComponent(path.split("/").pop() || "");
        approvals = approvals.filter((a) => a.id !== id);
        return json({ ok: true });
      }
      if (path === "/v1/agent/runs" && method === "POST") {
        return json({ runId: "run_pwa_1", sessionId: "ses_pwa_1" });
      }
      if (path === "/v1/agent/runs" && method === "GET") {
        return json({ items: [] });
      }
      if (path === "/v1/agent/runs/run_pwa_1/stream" && method === "GET") {
        const sse = [
          'data: {"type":"status","status":"running"}',
          "",
          'data: {"type":"delta","text":"Réponse "}',
          "",
          'data: {"type":"delta","text":"PWA prête."}',
          "",
          'data: {"type":"done","status":"completed","result":"Réponse PWA prête.","error":null}',
          "",
          "",
        ].join("\n");
        return route.fulfill({ status: 200, contentType: "text/event-stream", body: sse });
      }
      if (path === "/v1/voice/transcribe" && method === "POST") {
        return json({ text: "bonjour depuis la voix" });
      }
      if (path === "/v1/agent/runs/run_pwa_1" && method === "GET") {
        runPolls += 1;
        const completed = runPolls >= 2;
        return json({
          run: completed
            ? { id: "run_pwa_1", status: "completed", result: "Réponse PWA prête." }
            : { id: "run_pwa_1", status: "running" },
          messages: [],
        });
      }
      if (path === "/v1/browser/screenshot") {
        return route.fulfill({ status: 200, contentType: "image/png", body: png });
      }
      if (path === "/v1/push/key") {
        return json({ publicKey: "AAAA" });
      }
      return json({});
    });

    await page.goto("http://127.0.0.1:4173/app");
    await expect(page.locator("#auth")).toBeVisible();
    await page.locator("#key").fill("wsk_e2e_test_key");
    await page.locator("#loginBtn").click();
    await expect(page.locator("#main")).toBeVisible();

    // Approbation distante (agent) : carte visible puis résolution.
    await expect(page.getByText("Approbation requise — run_shell")).toBeVisible({ timeout: 8000 });
    await page.getByRole("button", { name: "Autoriser" }).click();
    await expect.poll(() => allowBody?.allow).toBe(true);
    await expect(page.getByText("Approbation requise — run_shell")).toHaveCount(0);

    // Pièce jointe mobile + envoi + streaming SSE en direct.
    await page.locator("#fileInput").setInputFiles({ name: "photo.png", mimeType: "image/png", buffer: Buffer.from("fake-png") });
    await expect(page.locator(".file-chip")).toContainText("photo.png");
    await page.locator("#prompt").fill("Bonjour PWA");
    await page.locator("#speakBtn").click();
    await expect(page.locator("#speakBtn")).toHaveText("🔊");
    await page.locator("#sendBtn").click();
    await expect(page.getByText("Bonjour PWA")).toBeVisible();
    await expect(page.getByText("Réponse PWA prête.")).toBeVisible({ timeout: 15000 });
    const runPost = requests.find((r) => r.method === "POST" && r.url === "/v1/agent/runs" && r.body?.includes("Bonjour PWA"));
    expect(runPost).toBeTruthy();
    expect(runPost?.body).toContain("attachments");
    expect(runPost?.body).toContain("photo.png");
    expect(requests.some((r) => r.url === "/v1/agent/runs/run_pwa_1/stream")).toBe(true);
    await expect(page.locator("#micBtn")).toBeVisible();
    await expect(page.locator("#fileBtn")).toBeVisible();

    // Vue navigateur en direct : capture PNG chargée en blob.
    await page.getByRole("button", { name: "📺" }).click();
    await expect(page.locator("#browserView")).toBeVisible();
    await expect(page.locator("#browserShot")).toHaveAttribute("src", /^blob:/, { timeout: 8000 });
    await expect(page.locator("#browserMsg")).toContainText("mise à jour");
    expect(requests.some((r) => r.url === "/v1/browser/screenshot")).toBe(true);
  });

  test("file hors ligne, glisser-déposer et approbation depuis une notification push", async ({ page }) => {
    let failPost = true;
    let allowBody: { allow?: boolean } | null = null;
    const requests: { method: string; url: string; body?: string }[] = [];
    await page.route("**/app", (route) => route.fulfill({ status: 200, contentType: "text/html; charset=utf-8", body: pwaHtml }));
    await page.route("**/app/sw.js", (route) => route.fulfill({ status: 200, contentType: "application/javascript", body: "self.addEventListener('install',()=>self.skipWaiting());" }));
    await page.route("**/app/manifest.webmanifest", (route) => route.fulfill({ status: 200, contentType: "application/manifest+json", body: "{}" }));
    await page.route("**/app/icon.png", (route) => route.fulfill({ status: 200, contentType: "image/png", body: png }));
    await page.route("**/v1/**", async (route) => {
      const req = route.request();
      const url = new URL(req.url());
      const path = url.pathname;
      const method = req.method();
      const body = req.postData();
      requests.push({ method, url: path, body: body ?? undefined });
      const json = (data: unknown) => route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(data) });
      if (path === "/v1/agent/approvals" && method === "GET") return json({ items: [] });
      if (path.startsWith("/v1/agent/approvals/") && method === "POST") {
        allowBody = JSON.parse(body || "{}");
        return json({ ok: true });
      }
      if (path === "/v1/agent/runs" && method === "POST") {
        if (failPost) return route.abort("failed");
        return json({ runId: "run_offline_1", sessionId: "ses_offline_1" });
      }
      if (path === "/v1/agent/runs" && method === "GET") return json({ items: [] });
      if (path === "/v1/agent/runs/run_offline_1/stream") {
        const sse = 'data: {"type":"done","status":"completed","result":"Réponse différée prête.","error":null}\n\n';
        return route.fulfill({ status: 200, contentType: "text/event-stream", body: sse });
      }
      return json({});
    });
    await page.goto("http://127.0.0.1:4173/app");
    await page.locator("#key").fill("wsk_offline_test");
    await page.locator("#loginBtn").click();
    await expect(page.locator("#main")).toBeVisible();

    // Hors ligne : le message est mis en file d'attente puis envoyé au retour du réseau.
    await page.locator("#prompt").fill("Message hors ligne");
    await page.locator("#sendBtn").click();
    await expect(page.getByText("Hors ligne — message conservé et envoyé dès le retour du réseau.")).toBeVisible();
    await expect(page.locator("#queueBadge")).toContainText("1 hors ligne");
    failPost = false;
    await page.evaluate(() => window.dispatchEvent(new Event("online")));
    await expect(page.getByText("Réponse différée prête.")).toBeVisible({ timeout: 15000 });
    await expect(page.locator("#queueBadge")).toHaveText("");
    await expect(page.locator("#cameraBtn")).toBeVisible();
    await page.locator("#sessionsBtn").click();
    await expect(page.locator("#sessionsPanel")).toContainText("Conversations");
    await expect(page.locator("#sessionsPanel")).toContainText("File d'attente hors ligne");
    await page.locator("#sessionsClose").click();
    await expect(page.locator("#sessionsPanel")).not.toHaveClass(/open/);

    // Glisser-déposer de pièces jointes.
    await page.evaluate(() => {
      const dt = new DataTransfer();
      dt.items.add(new File(["contenu"], "drop.txt", { type: "text/plain" }));
      document.dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: dt }));
    });
    await expect(page.locator(".file-chip")).toContainText("drop.txt");

    // Action « Autoriser » depuis la notification push (message du service worker).
    await page.evaluate(() => {
      navigator.serviceWorker.dispatchEvent(new MessageEvent("message", { data: { type: "approval", id: "apr_push_1", allow: true } }));
    });
    await expect.poll(() => allowBody?.allow).toBe(true);
    expect(requests.some((r) => r.method === "POST" && r.url === "/v1/agent/approvals/apr_push_1" && r.body?.includes("true"))).toBe(true);
  });
});
