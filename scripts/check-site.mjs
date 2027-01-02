#!/usr/bin/env node
// Vérifie le site statique Wroom (docs/) : liens internes, ancres, assets, IDs dupliqués, métadonnées.
// Aucune dépendance externe — utilisable en local et dans le workflow GitHub Pages.
import { readFileSync, readdirSync, statSync, existsSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const docsDir = join(root, "docs");
const errors = [];
const warnings = [];
const pages = new Map();

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    const full = join(dir, name);
    const st = statSync(full);
    if (st.isDirectory()) walk(full, out);
    else out.push(full);
  }
  return out;
}

function attr(tag, name) {
  const re = new RegExp(`\\b${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)')`, "i");
  const m = tag.match(re);
  return m ? (m[1] ?? m[2] ?? "") : null;
}

function lineOf(text, index) {
  return text.slice(0, index).split("\n").length;
}

function collectIds(file, html) {
  const ids = new Map();
  const re = /\bid\s*=\s*(?:"([^"]+)"|'([^']+)')/gi;
  let m;
  while ((m = re.exec(html))) {
    const id = m[1] ?? m[2];
    if (!ids.has(id)) ids.set(id, []);
    ids.get(id).push(lineOf(html, m.index));
    if (ids.get(id).length > 1) {
      errors.push(`${relative(root, file)}:${lineOf(html, m.index)} identifiant dupliqué « ${id} »`);
    }
  }
  return ids;
}

const htmlFiles = existsSync(docsDir)
  ? walk(docsDir).filter((f) => f.endsWith(".html")).sort()
  : [];
if (!htmlFiles.length) {
  console.error("Aucune page HTML trouvée dans docs/.");
  process.exit(1);
}

for (const file of htmlFiles) {
  const html = readFileSync(file, "utf8");
  pages.set(file, { html, ids: collectIds(file, html) });
}

const requiredPages = [
  "docs/index.html",
  "docs/en/index.html",
  "docs/documentation/index.html",
  "docs/en/documentation/index.html",
];
for (const rel of requiredPages) {
  if (!existsSync(join(root, rel))) errors.push(`Page requise manquante : ${rel}`);
}

let checkedLinks = 0;
let checkedAssets = 0;

for (const [file, { html, ids }] of pages) {
  const relFile = relative(root, file);
  const lang = attr((html.match(/<html\b[^>]*>/i) || [""])[0], "lang");
  if (!lang) errors.push(`${relFile}: attribut lang manquant sur <html>`);
  const title = html.match(/<title>([^<]*)<\/title>/i);
  if (!title || !title[1].trim()) errors.push(`${relFile}: <title> manquant`);
  if (!/<meta\s+name="viewport"/i.test(html)) errors.push(`${relFile}: meta viewport manquante`);
  if (!/<meta\s+name="description"\s+content="[^"]{40,}"/i.test(html)) errors.push(`${relFile}: meta description manquante ou trop courte`);
  if (!/<link\s+rel="canonical"\s+href="https:\/\/actionazero\.github\.io\/wroom\//i.test(html)) errors.push(`${relFile}: lien canonical manquant ou incorrect`);
  if (!/assets\/js\/site\.js/.test(html)) errors.push(`${relFile}: script site.js non référencé`);
  if (!/assets\/css\/site\.css/.test(html)) errors.push(`${relFile}: feuille site.css non référencée`);

  // Attributs href/src
  const tagRe = /<(a|link|img|script|source)\b[^>]*>/gi;
  let m;
  while ((m = tagRe.exec(html))) {
    const tag = m[0];
    const tagname = m[1].toLowerCase();
    const line = lineOf(html, m.index);
    if (tagname === "img") {
      if (attr(tag, "alt") === null) errors.push(`${relFile}:${line} <img> sans attribut alt`);
      const src = attr(tag, "src");
      if (src && !src.startsWith("data:")) checkAsset(src, relFile, line);
    }
    if (tagname === "script") {
      const src = attr(tag, "src");
      if (src) checkAsset(src, relFile, line);
    }
    if (tagname === "link") {
      const rel = (attr(tag, "rel") || "").toLowerCase();
      const href = attr(tag, "href");
      if (href && ["stylesheet", "icon", "apple-touch-icon", "preload", "manifest"].includes(rel)) checkAsset(href, relFile, line);
    }
    const href = attr(tag, "href");
    if (href !== null && ["a", "link"].includes(tagname)) {
      const rel = (attr(tag, "rel") || "").toLowerCase();
      if (tagname === "link" && rel !== "canonical" && rel !== "alternate") continue;
      checkLink(href, file, relFile, line);
    }
  }

  // Images distantes / data-zoom : vérifier data-caption
  const zoomRe = /<img\b[^>]*data-zoom[^>]*>/gi;
  let z;
  while ((z = zoomRe.exec(html))) {
    if (!attr(z[0], "data-caption")) warnings.push(`${relFile}:${lineOf(html, z.index)} capture sans data-caption`);
  }
}

function checkAsset(ref, relFile, line) {
  if (/^(https?:)?\/\//i.test(ref) || ref.startsWith("data:") || ref.startsWith("mailto:") || ref.startsWith("#")) return;
  const clean = ref.split("#")[0].split("?")[0];
  if (!clean) return;
  const target = resolve(dirname(join(root, relFile)), clean);
  checkedAssets++;
  if (!existsSync(target)) errors.push(`${relFile}:${line} asset introuvable « ${ref} »`);
  else if (target.startsWith(docsDir + sep) === false) warnings.push(`${relFile}:${line} asset hors docs/ « ${ref} »`);
}

function checkLink(href, file, relFile, line) {
  if (!href || href.startsWith("mailto:") || href.startsWith("tel:") || href.startsWith("javascript:")) return;
  if (/^https?:\/\//i.test(href)) return;
  if (href.startsWith("//")) return;
  checkedLinks++;
  const [pathPart, ...hashParts] = href.split("#");
  const fragment = hashParts.length ? decodeURIComponent(hashParts.join("#")) : "";
  let targetFile;
  if (!pathPart) targetFile = file;
  else {
    const clean = pathPart.split("?")[0];
    const target = resolve(dirname(file), clean);
    if (existsSync(target) && statSync(target).isDirectory()) targetFile = join(target, "index.html");
    else targetFile = target;
    if (!existsSync(targetFile)) {
      errors.push(`${relFile}:${line} lien interne cassé « ${href} » (fichier ${relative(root, targetFile)} introuvable)`);
      return;
    }
    if (!targetFile.startsWith(docsDir + sep)) {
      warnings.push(`${relFile}:${line} lien hors docs/ « ${href} »`);
      return;
    }
  }
  if (fragment) {
    const targetPage = pages.get(targetFile);
    if (targetPage && !targetPage.ids.has(fragment)) {
      errors.push(`${relFile}:${line} ancre introuvable « ${href} » (#${fragment} absent de ${relative(root, targetFile)})`);
    } else if (!targetPage && targetFile.endsWith(".html") && existsSync(targetFile)) {
      const tIds = collectIds(targetFile, readFileSync(targetFile, "utf8"));
      if (!tIds.has(fragment)) errors.push(`${relFile}:${line} ancre introuvable « ${href} »`);
    }
  }
}

// Vérifications de cohérence documentaire
const frDocs = pages.get(join(docsDir, "documentation", "index.html"));
const enDocs = pages.get(join(docsDir, "en", "documentation", "index.html"));
const frRequired = ["installation", "fournisseurs", "studio", "studio-mission", "studio-objectifs", "studio-competences", "studio-equipe", "studio-evaluations", "studio-coffre", "studio-identite", "bibliotheque", "connecteurs-meta", "memoire", "sante-performance", "mises-a-jour", "depannage", "faq"];
const enRequired = ["installation", "providers", "studio", "studio-mission", "studio-goals", "studio-skills", "studio-team", "studio-evals", "studio-vault", "studio-identity", "library", "meta-connectors", "memory", "health-performance", "updates", "troubleshooting", "faq"];
for (const id of frRequired) if (frDocs && !frDocs.ids.has(id)) errors.push(`docs/documentation/index.html : section requise manquante #${id}`);
for (const id of enRequired) if (enDocs && !enDocs.ids.has(id)) errors.push(`docs/en/documentation/index.html : section requise manquante #${id}`);

// Vérifie les fichiers de thème et captures référencées
for (const shot of ["studio", "library", "agent", "mission", "goals", "skills", "team", "evals", "vault", "toon", "toon-ui", "connectors", "publish", "diagnostics", "providers", "memory", "automations"]) {
  const p = join(docsDir, "assets", "screens", `${shot}.webp`);
  if (!existsSync(p)) errors.push(`Capture manquante : docs/assets/screens/${shot}.webp`);
}
for (const f of [".nojekyll", "assets/css/site.css", "assets/js/site.js", "assets/img/og-image.png", "assets/img/wroom-logo.png", "assets/img/favicon.ico"]) {
  if (!existsSync(join(docsDir, f))) errors.push(`Fichier de site manquant : docs/${f}`);
}

// Le JS ne doit pas référencer d'icônes absentes du sprite.
const js = readFileSync(join(docsDir, "assets", "js", "site.js"), "utf8");
const definedIcons = new Set([...js.matchAll(/"i-[a-z0-9-]+":/g)].map((m) => m[0].slice(1, -2)));
for (const [file, { html }] of pages) {
  for (const m of html.matchAll(/href="#(i-[a-z0-9-]+)"/g)) {
    if (!definedIcons.has(m[1])) errors.push(`${relative(root, file)} icône inconnue « ${m[1]} »`);
  }
}

console.log(`Site Wroom : ${pages.size} pages, ${checkedLinks} liens internes, ${checkedAssets} assets vérifiés, ${definedIcons.size} icônes.`);
if (warnings.length) {
  console.log(`\nAvertissements (${warnings.length}) :`);
  for (const w of warnings) console.log(`  - ${w}`);
}
if (errors.length) {
  console.error(`\nErreurs (${errors.length}) :`);
  for (const e of errors) console.error(`  - ${e}`);
  process.exit(1);
}
console.log("Aucune erreur détectée.");
