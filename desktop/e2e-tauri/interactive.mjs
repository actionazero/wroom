// Real Tauri WebDriver interactive E2E: configures the mock LLM, creates a Space, backups,
// runs an agent with a sensitive tool approval, checks audit/FTS/diagnostics and PWA endpoint.
// Usage: tauri-driver --native-driver /usr/bin/WebKitWebDriver &  then node e2e-tauri/interactive.mjs
import path from "node:path";
import process from "node:process";
import { startMockLlm } from "./mock-llm.mjs";

const base = process.env.TAURI_DRIVER_URL || "http://127.0.0.1:4444";
const app = process.env.WROOM_E2E_APP || path.resolve("desktop/src-tauri/target/release/wroom");
const apiBase = process.env.WROOM_E2E_API || "http://127.0.0.1:47821";
const apiKey = process.env.WROOM_BOOTSTRAP_API_KEY || "wsk_e2e_tauri_0123456789";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function httpJson(method, url, body, headers = {}) {
  const res = await fetch(url, {
    method,
    headers: { "Content-Type": "application/json", ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await res.text();
  let json = null;
  try { json = JSON.parse(text); } catch { /* plain */ }
  return { res, text, json };
}

async function waitDriver() {
  for (let i = 0; i < 120; i++) {
    try {
      const { res } = await httpJson("GET", `${base}/status`);
      if (res.ok) return;
    } catch { /* retry */ }
    await sleep(500);
  }
  throw new Error(`tauri-driver injoignable sur ${base}`);
}

async function waitApi() {
  for (let i = 0; i < 90; i++) {
    try {
      const { res } = await httpJson("GET", `${apiBase}/v1/health`);
      if (res.ok) return;
    } catch { /* retry */ }
    await sleep(500);
  }
  throw new Error(`API locale injoignable sur ${apiBase}`);
}

let sessionId = null;
async function wd(method, endpoint, body) {
  const { res, text, json } = await httpJson(method, `${base}${endpoint}`, body);
  if (!res.ok) throw new Error(`${method} ${endpoint} -> HTTP ${res.status}: ${text.slice(0, 400)}`);
  return json && Object.prototype.hasOwnProperty.call(json, "value") ? json.value : json;
}

async function main() {
  const mock = await startMockLlm(0);
  try {
    await waitDriver();
    const session = await wd("POST", "/session", {
      capabilities: { alwaysMatch: { "tauri:options": { application: app } } },
    });
    sessionId = session.sessionId;
    if (!sessionId) throw new Error(`sessionId absent: ${JSON.stringify(session)}`);
    const exec = (script, args = []) => wd("POST", `/session/${sessionId}/execute/sync`, { script, args });
    const execAsync = (script, args = []) => wd("POST", `/session/${sessionId}/execute/async`, { script, args });
    const invoke = async (command, input = {}) => {
      const result = await execAsync(
        "const cb = arguments[arguments.length - 1]; window.muse.invoke(arguments[0], arguments[1]).then((r) => cb(r)).catch((e) => cb({ ok: false, error: String(e) }));",
        [command, input],
      );
      if (!result || result.ok !== true) throw new Error(`Commande ${command} échouée: ${JSON.stringify(result)}`);
      return result.data;
    };
    const waitText = async (needle, timeoutMs = 45000) => {
      const end = Date.now() + timeoutMs;
      let lastError = "";
      while (Date.now() < end) {
        try {
          if (await exec("return !!(document.body && document.body.innerText.includes(arguments[0]));", [needle])) return;
        } catch (e) {
          lastError = String(e && e.message ? e.message : e);
        }
        await sleep(500);
      }
      let diag = "";
      try { diag = await exec("return document.body ? document.body.innerText.slice(0, 800) : 'NO_BODY';"); } catch (e) { diag = String(e); }
      throw new Error(`Texte introuvable: ${needle} — ${diag} (${lastError})`);
    };
    const clickButtonText = async (label, timeoutMs = 20000) => {
      const end = Date.now() + timeoutMs;
      while (Date.now() < end) {
        const clicked = await exec(
          "const label=arguments[0]; const b=[...document.querySelectorAll('button')].find(x=>x.innerText.trim()===label); if(!b) return false; b.click(); return true;",
          [label],
        );
        if (clicked === true) return;
        await sleep(300);
      }
      throw new Error(`Bouton introuvable: ${label}`);
    };

    await sleep(1500);
    await waitText("Studio", 60000);
    await waitApi();

    // Configure the seeded Ollama provider to point at the local deterministic mock.
    const saved = await invoke("provider.save", {
      id: "ollama", kind: "ollama", label: "Mock Ollama", baseUrl: mock.url,
      chatModel: "mock", imageModel: "", videoModel: "", enabled: true, forceModels: true,
    });
    if (!saved || saved.id !== "ollama") throw new Error("provider.save n'a pas renvoyé le fournisseur ollama");
    const checked = await invoke("provider.test", { id: "ollama" });
    if (!checked || checked.state !== "ready") throw new Error(`provider.test mock non prêt: ${JSON.stringify(checked)}`);

    // Memory 0.46: preferences, interests, memories and location are visible in the real Memory panel,
    // injected into chat prompts, then deletions/clear-all disappear from the next prompt.
    const auth = { Authorization: `Bearer ${apiKey}` };
    await invoke("agent.settingsSet", { key: "userPreferences", value: "- préfère le thé à la menthe E2E" });
    await invoke("agent.settingsSet", { key: "userInterests", value: "cuisine marocaine E2E" });
    await invoke("agent.settingsSet", { key: "userLocation", value: "Rabat, Maroc" });
    const addedMemory = await invoke("memory.add", { text: "Souvenir E2E à supprimer", tags: "e2e" });
    if (!addedMemory || !addedMemory.id) throw new Error(`memory.add sans id: ${JSON.stringify(addedMemory)}`);
    const overview = await invoke("memory.overview", {});
    if (overview.preferences !== "- préfère le thé à la menthe E2E" || overview.interests !== "cuisine marocaine E2E" || overview.location?.label !== "Rabat, Maroc" || !overview.memories?.some((m) => m.text === "Souvenir E2E à supprimer")) {
      throw new Error(`memory.overview incomplet: ${JSON.stringify(overview)}`);
    }
    await clickButtonText("Paramètres");
    await waitText("Mémoire", 15000);
    await clickButtonText("Mémoire");
    await waitText("Ce que Wroom a mémorisé", 15000);
    await waitText("Souvenir E2E à supprimer", 15000);
    await waitText("Rabat, Maroc", 15000);
    const sendChat = async (prompt) => {
      const r = await httpJson("POST", `${apiBase}/v1/chat`, { prompt }, auth);
      if (r.res.status !== 201) throw new Error(`POST /v1/chat -> ${r.res.status}: ${r.text}`);
      const jobId = r.json?.id;
      if (!jobId) throw new Error(`job chat sans id: ${r.text}`);
      const deadline = Date.now() + 45000;
      let job = null;
      while (Date.now() < deadline) {
        const st = await httpJson("GET", `${apiBase}/v1/jobs/${encodeURIComponent(jobId)}`, undefined, auth);
        job = st.json;
        if (job && ["completed", "failed", "cancelled"].includes(job.state)) break;
        await sleep(300);
      }
      if (!job || job.state !== "completed") throw new Error(`job chat non terminé: ${JSON.stringify(job)}`);
      return job;
    };
    await sendChat("Bonjour E2E un");
    const seenWithMemory = mock.seen[mock.seen.length - 1];
    const promptWithMemory = (seenWithMemory?.messages ?? []).map((m) => m.content || "").join("\n");
    if (!promptWithMemory.includes("préfère le thé à la menthe E2E") || !promptWithMemory.includes("cuisine marocaine E2E") || !promptWithMemory.includes("Souvenir E2E à supprimer")) {
      throw new Error(`Mémoire absente du prompt: ${promptWithMemory.slice(0, 500)}`);
    }
    const cleared = await invoke("memory.clearAll", {});
    if (!cleared || cleared.cleared !== "all") throw new Error(`memory.clearAll échoué: ${JSON.stringify(cleared)}`);
    const overviewAfter = await invoke("memory.overview", {});
    if (overviewAfter.preferences !== "" || overviewAfter.interests !== "" || overviewAfter.location?.label !== "" || (overviewAfter.memories ?? []).length !== 0) {
      throw new Error(`memory.clearAll incomplet: ${JSON.stringify(overviewAfter)}`);
    }
    await sendChat("Bonjour E2E deux");
    const seenAfterClear = mock.seen[mock.seen.length - 1];
    const promptAfterClear = (seenAfterClear?.messages ?? []).map((m) => m.content || "").join("\n");
    if (promptAfterClear.includes("préfère le thé à la menthe E2E") || promptAfterClear.includes("cuisine marocaine E2E") || promptAfterClear.includes("Souvenir E2E à supprimer")) {
      throw new Error(`Mémoire supprimée encore présente dans le prompt: ${promptAfterClear.slice(0, 500)}`);
    }

    // Create a Space through the real backend and verify it renders in the WebView.
    const space = await invoke("space.save", {
      title: "Espace Tauri E2E", description: "Créé par le test WebDriver réel",
      html: "<h1 id='t'>Espace Tauri E2E</h1><script>document.getElementById('t').dataset.ready='1';</script>",
    });
    if (!space || !space.space || !space.space.id) throw new Error("space.save n'a pas renvoyé d'espace");
    await clickButtonText("Espaces");
    await waitText("Espace Tauri E2E", 15000);
    await waitText("Espaces interactifs", 15000);

    // Backup create + verify + stage restore.
    const backup = await invoke("agent.backupCreate", {});
    const backupName = backup?.backup?.name;
    if (!backupName) throw new Error(`agent.backupCreate sans nom: ${JSON.stringify(backup)}`);
    const verified = await invoke("agent.backupVerify", { name: backupName });
    if (!verified || verified.ok !== true) throw new Error(`agent.backupVerify échoué: ${JSON.stringify(verified)}`);
    const staged = await invoke("agent.backupRestore", { name: backupName });
    if (!staged || staged.staged !== true) throw new Error(`agent.backupRestore échoué: ${JSON.stringify(staged)}`);

    // Real agent run through the public API with the mock model: first turn asks approval for run_shell.
    const start = await httpJson("POST", `${apiBase}/v1/agent/runs`, { prompt: "Test Tauri E2E", source: "api" }, auth);
    if (start.res.status !== 202) throw new Error(`POST /v1/agent/runs -> ${start.res.status}: ${start.text}`);
    const runId = start.json?.runId;
    const sessionIdRun = start.json?.sessionId;
    if (!runId) throw new Error(`runId absent: ${start.text}`);

    // The real approval dialog must appear in the WebView; approve it for one hour.
    await waitText("Approbation d'outil", 30000);
    await clickButtonText("Pour cette tâche");
    let run = null;
    const deadline = Date.now() + 45000;
    while (Date.now() < deadline) {
      const st = await httpJson("GET", `${apiBase}/v1/agent/runs/${encodeURIComponent(runId)}`, undefined, auth);
      run = st.json?.run;
      if (run && ["completed", "failed", "cancelled"].includes(run.status)) break;
      await sleep(500);
    }
    if (!run || run.status !== "completed") throw new Error(`Run agent non terminé: ${JSON.stringify(run)}`);
    if (!String(run.result || "").includes("Tauri E2E terminé")) throw new Error(`Résultat inattendu: ${JSON.stringify(run.result)}`);
    const audit = await httpJson("GET", `${apiBase}/v1/agent/audit?limit=50`, undefined, auth);
    if (!audit.json?.items?.some((it) => it.tool === "run_shell" && it.status === "ok")) {
      throw new Error("Audit: exécution run_shell approuvée introuvable");
    }

    // FTS global search finds the conversation/message created by the run.
    const search = await invoke("search.global", { query: "Tauri E2E", limit: 10 });
    if (!search || !Array.isArray(search.items) || search.items.length === 0) throw new Error("search.global n'a rien trouvé");

    // Diagnostics backend + screens.
    const diag = await invoke("diagnostics.status", {});
    if (!diag || !diag.version || !diag.worker || !diag.agentDb?.ok) throw new Error(`diagnostics.status incomplet: ${JSON.stringify(diag)}`);
    const selfTest = await invoke("diagnostics.selfTest", {});
    if (!selfTest || selfTest.ok !== true) throw new Error(`diagnostics.selfTest échoué: ${JSON.stringify(selfTest)}`);
    const healthReport = await invoke("diagnostics.health", {});
    if (!healthReport || typeof healthReport.score !== "number" || !Array.isArray(healthReport.checks) || !healthReport.storage || !healthReport.runtime) {
      throw new Error(`diagnostics.health incomplet: ${JSON.stringify(healthReport)}`);
    }
    const health = await httpJson("GET", `${apiBase}/v1/health`);
    if (!health.res.ok || health.json?.status !== "ok") throw new Error(`/v1/health: ${health.text}`);
    const socialPresets = await invoke("media.socialPresets", {});
    if (!socialPresets || !Array.isArray(socialPresets.items) || socialPresets.items.length < 8) {
      throw new Error(`media.socialPresets incomplet: ${JSON.stringify(socialPresets)}`);
    }
    const characters = await invoke("character.list", {});
    if (!characters || !Array.isArray(characters.items)) {
      throw new Error(`character.list incomplet: ${JSON.stringify(characters)}`);
    }
    const promptPresets = await invoke("promptPreset.list", {});
    if (!promptPresets || !Array.isArray(promptPresets.items)) {
      throw new Error(`promptPreset.list incomplet: ${JSON.stringify(promptPresets)}`);
    }
    const savedViews = await invoke("library.views", {});
    if (!savedViews || !Array.isArray(savedViews.items)) {
      throw new Error(`library.views incomplet: ${JSON.stringify(savedViews)}`);
    }
    if (typeof health.json?.health?.score !== "number" || !health.json?.performance?.process) {
      throw new Error(`/v1/health sans health/performance: ${health.text.slice(0, 300)}`);
    }
    const pwa = await httpJson("GET", `${apiBase}/app`);
    if (!pwa.res.ok || !pwa.text.includes("wroom_pwa_queue")) throw new Error("PWA /app incomplète");

    // Activity and Diagnostics screens render real data.
    await clickButtonText("Activité");
    await waitText("Journal d'audit complet", 15000);
    await waitText("run_shell", 15000);
    await clickButtonText("Diagnostics");
    await waitText("Service et composants", 15000);
    await waitText("Chiffrement et clés", 15000);
    await waitText("Santé & entretien", 15000);
    await waitText("Performances et stockage", 15000);

    const bodyLen = await exec("return document.body.innerText.length;");
    if (!(bodyLen > 100)) throw new Error("WebView vide");
    console.log(`Tauri interactive E2E OK: provider mock, mémoire (affichage/prompt/effacement), espace, sauvegarde vérifiée, run agent ${runId} avec approbation, audit, FTS, diagnostics, PWA (${bodyLen} caractères, session ${sessionIdRun}).`);
  } finally {
    if (sessionId) {
      try { await httpJson("DELETE", `${base}/session/${sessionId}`); } catch { /* ignore */ }
    }
    await mock.close();
  }
}

try {
  await main();
} catch (e) {
  console.error(e && e.stack ? e.stack : e);
  process.exit(1);
}
