// Real Tauri WebView smoke test through tauri-driver + WebKitWebDriver (Linux).
// Usage: tauri-driver --native-driver /usr/bin/WebKitWebDriver &  then  node e2e-tauri/smoke.mjs
import path from "node:path";
import process from "node:process";

const base = process.env.TAURI_DRIVER_URL || "http://127.0.0.1:4444";
const app = process.env.WROOM_E2E_APP || path.resolve("desktop/src-tauri/target/release/wroom");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function http(method, url, body) {
  const res = await fetch(url, {
    method,
    headers: { "Content-Type": "application/json" },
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
      const { res } = await http("GET", `${base}/status`);
      if (res.ok) return;
    } catch { /* retry */ }
    await sleep(500);
  }
  throw new Error(`tauri-driver injoignable sur ${base}`);
}

let sessionId = null;
async function wd(method, endpoint, body) {
  const { res, text, json } = await http(method, `${base}${endpoint}`, body);
  if (!res.ok) throw new Error(`${method} ${endpoint} -> HTTP ${res.status}: ${text.slice(0, 300)}`);
  return json && Object.prototype.hasOwnProperty.call(json, "value") ? json.value : json;
}

async function main() {
  await waitDriver();
  const session = await wd("POST", "/session", {
    capabilities: { alwaysMatch: { "tauri:options": { application: app } } },
  });
  sessionId = session.sessionId;
  if (!sessionId) throw new Error(`sessionId absent: ${JSON.stringify(session)}`);
  const exec = (script, args = []) => wd("POST", `/session/${sessionId}/execute/sync`, { script, args });
  const waitText = async (needle, timeoutMs = 45000) => {
    const end = Date.now() + timeoutMs;
    let lastError = "";
    while (Date.now() < end) {
      try {
        if (await exec("return !!(document.body && document.body.innerText.includes(arguments[0]));", [needle])) return;
      } catch (e) {
        // WebKitWebDriver returns "no such frame / unload event" while the WebView finishes a navigation.
        lastError = String(e && e.message ? e.message : e);
      }
      await sleep(600);
    }
    let diag = "";
    try {
      diag = await exec("return JSON.stringify({title: document.title, url: location.href, text: document.body ? document.body.innerText.slice(0, 600) : 'NO_BODY'});");
    } catch (e) { diag = `diag-error: ${e.message}`; }
    throw new Error(`Texte introuvable dans la WebView Tauri: ${needle} — ${diag} (${lastError})`);
  };
  await sleep(1500);
  await waitText("Studio", 60000);
  let title = "";
  for (let i = 0; i < 10; i++) {
    try { title = await exec("return document.title;"); break; } catch { await sleep(500); }
  }
  if (!String(title).includes("Wroom")) throw new Error(`Titre inattendu: ${title}`);
  const screens = [
    ["Connecteurs", "Connecteurs & outils"],
    ["Espaces", "Espaces interactifs"],
    ["Activité", "Journal d'audit complet"],
    ["Diagnostics", "Service et composants"],
    ["Objectifs", "Objectifs"],
    ["Automatisations", "Automatisations"],
    ["Bibliothèque", "Bibliothèque"],
    ["Studio", "aimeriez-vous créer"],
  ];
  for (const [label, expected] of screens) {
    const clicked = await exec(
      "const label=arguments[0]; const b=[...document.querySelectorAll('button')].find(x=>x.innerText.trim()===label); if(!b) return false; b.click(); return true;",
      [label],
    );
    if (clicked !== true) throw new Error(`Bouton ${label} introuvable dans la WebView Tauri`);
    await waitText(expected, 15000);
  }
  const bodyLen = await exec("return document.body.innerText.length;");
  if (!(bodyLen > 100)) throw new Error("WebView vide");
  console.log(`Tauri WebDriver OK: ${app} — titre="${title}", ${screens.length} écrans rendus (${bodyLen} caractères).`);
}

try {
  await main();
} finally {
  if (sessionId) {
    try { await http("DELETE", `${base}/session/${sessionId}`); } catch { /* ignore */ }
  }
}
