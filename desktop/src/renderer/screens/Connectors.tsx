import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Brain, CheckCircle2, Copy, Download, Eye, Globe, Mic, Pencil, Play, Plus, RefreshCw, Save, Sparkles, Terminal, Trash2, Upload, Volume2, XCircle } from "lucide-react";
import type { AgentSettings, AgentTool, BrowserStatus, Connector, ConnectorKind, McpServer, RagStatus, RoutingStatus, ServiceStatus, SkillTool, VoiceStatus } from "@shared/agent";
import { t } from "@shared/i18n";
import { call } from "../lib/api";
import { onEntity, pushToast, useUi } from "../lib/store";
import { navigate } from "../lib/router";
import { Confirm, Dialog } from "../components/Overlay";
import { Button, Field, IconButton, Pill, SectionTitle, Segmented, Spinner, Switch, TextInput } from "../components/ui";
import { ConnectionsVault } from "./ConnectionsVault";

type Tab = "connectors" | "mcp" | "tools" | "vault" | "runtime";

const SKILL_SOURCE_LABEL: Record<string, string> = { auto: "Auto", learned: "Apprise", manual: "Manuel" };

function skillSuccessRate(s: SkillTool): number {
  const used = s.usageCount ?? 0;
  if (used <= 0) return 0;
  return Math.round(((s.successCount ?? 0) / used) * 100);
}

interface ConnectorForm {
  id?: string;
  kind: string;
  label: string;
  enabled: boolean;
  fields: Record<string, string>;
}

function ConnectorDialog({ open, kinds, initial, onClose, onSaved }: { open: boolean; kinds: ConnectorKind[]; initial: ConnectorForm; onClose: () => void; onSaved: () => void }) {
  const [form, setForm] = useState<ConnectorForm>(initial);
  const [busy, setBusy] = useState(false);
  const [oauthBusy, setOauthBusy] = useState<"google" | "microsoft" | null>(null);
  const [openapiUrl, setOpenapiUrl] = useState("");
  const [importingSpec, setImportingSpec] = useState(false);
  const schema = kinds.find((k) => k.kind === form.kind);

  const importOpenApi = async () => {
    if (!openapiUrl.trim() || importingSpec) return;
    setImportingSpec(true);
    try {
      const r = await call<{ baseUrl: string; toolsJson: string; count: number }>("connector.openApiImport", { url: openapiUrl.trim() });
      setForm((cur) => ({
        ...cur,
        fields: {
          ...cur.fields,
          ...(r.baseUrl ? { baseUrl: r.baseUrl } : {}),
          toolsJson: r.toolsJson,
        },
      }));
      pushToast({ tone: "ok", title: t("OpenAPI importé"), body: t("{count} outil(s) généré(s)", { count: r.count }) }, 4000);
    } catch (e) {
      pushToast({ tone: "danger", title: (e as Error).message }, 7000);
    } finally {
      setImportingSpec(false);
    }
  };

  const oauth = async (provider: "google" | "microsoft") => {
    if (!form.id) return;
    setOauthBusy(provider);
    try {
      await call(provider === "google" ? "connector.oauthGoogle" : "connector.oauthMicrosoft", { id: form.id });
      pushToast({ tone: "ok", title: provider === "google" ? t("Connexion Google réussie") : t("Connexion Microsoft réussie") }, 4000);
      onSaved();
    } catch (e) {
      pushToast({ tone: "danger", title: (e as Error).message }, 7000);
    } finally {
      setOauthBusy(null);
    }
  };

  useEffect(() => {
    if (open) setForm(initial);
  }, [open, initial]);

  const save = async () => {
    const kind = kinds.find((k) => k.kind === form.kind);
    if (!kind) return;
    const config: Record<string, unknown> = {};
    const secrets: Record<string, string> = {};
    for (const f of kind.fields) {
      const val = form.fields[f.name] ?? "";
      if (f.secret) {
        if (val.trim()) secrets[f.name] = val.trim();
      } else if (f.type === "boolean") {
        config[f.name] = val === "true";
      } else if (val.trim()) {
        config[f.name] = val.trim();
      }
    }
    setBusy(true);
    try {
      await call("connector.save", { id: form.id, kind: form.kind, label: form.label.trim() || kind.label, config, secrets, enabled: form.enabled });
      pushToast({ tone: "ok", title: t("Connecteur enregistré") }, 2500);
      onSaved();
      onClose();
    } catch (e) {
      pushToast({ tone: "danger", title: (e as Error).message }, 6000);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={form.id ? t("Modifier le connecteur") : t("Nouveau connecteur")}
      width={560}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>{t("Annuler")}</Button>
          <Button variant="primary" loading={busy} onClick={() => void save()}>{t("Enregistrer")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        {!form.id && (
          <Field label={t("Type de connecteur")} htmlFor="con-kind">
            <select
              id="con-kind"
              value={form.kind}
              onChange={(e) => {
                const k = kinds.find((x) => x.kind === e.target.value);
                const fields: Record<string, string> = {};
                for (const f of k?.fields ?? []) fields[f.name] = f.type === "boolean" ? "true" : "";
                setForm({ ...form, kind: e.target.value, label: "", fields });
              }}
              className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink"
            >
              {kinds.map((k) => <option key={k.kind} value={k.kind}>{k.label}</option>)}
            </select>
          </Field>
        )}
        {schema && <p className="-mt-1 text-sm text-ink-2">{schema.description}</p>}
        <Field label={t("Nom")} htmlFor="con-label">
          <TextInput id="con-label" value={form.label} onChange={(e) => setForm({ ...form, label: e.target.value })} placeholder={schema?.label} />
        </Field>
        {schema?.fields.map((f) => (
          <Field key={f.name} label={`${f.label}${f.required ? " *" : ""}`} htmlFor={`con-${f.name}`}>
            {f.type === "boolean" ? (
              <select id={`con-${f.name}`} value={form.fields[f.name] ?? "true"} onChange={(e) => setForm({ ...form, fields: { ...form.fields, [f.name]: e.target.value } })} className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink">
                <option value="true">{t("Oui")}</option>
                <option value="false">{t("Non")}</option>
              </select>
            ) : form.kind === "customHttp" && f.name === "toolsJson" ? (
              <textarea
                id={`con-${f.name}`}
                rows={6}
                value={form.fields[f.name] ?? ""}
                onChange={(e) => setForm({ ...form, fields: { ...form.fields, [f.name]: e.target.value } })}
                spellCheck={false}
                className="w-full rounded-[12px] border border-line-strong bg-surface px-3 py-2 font-mono text-xs text-ink focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
              />
            ) : (
              <TextInput
                id={`con-${f.name}`}
                type={f.secret ? "password" : "text"}
                value={form.fields[f.name] ?? ""}
                onChange={(e) => setForm({ ...form, fields: { ...form.fields, [f.name]: e.target.value } })}
                placeholder={f.secret && form.id ? t("Laisser vide pour conserver le secret") : f.label}
                autoComplete="off"
              />
            )}
          </Field>
        ))}
        {form.kind === "customHttp" && (
          <div className="rounded-[12px] bg-ink/5 p-3">
            <div className="text-sm font-medium text-ink">{t("Importer une spécification OpenAPI")}</div>
            <p className="mt-1 text-xs text-ink-2">{t("Collez l'URL d'un document OpenAPI JSON : Wroom remplit l'URL de base et les outils (jusqu'à 40 opérations).")}</p>
            <div className="mt-2 flex flex-wrap items-center gap-2">
              <TextInput value={openapiUrl} onChange={(e) => setOpenapiUrl(e.target.value)} placeholder="https://api.exemple.com/openapi.json" className="h-9 min-w-[220px] flex-1" aria-label={t("URL OpenAPI")} />
              <Button size="sm" variant="secondary" loading={importingSpec} onClick={() => void importOpenApi()}>{t("Importer OpenAPI")}</Button>
            </div>
          </div>
        )}
        {form.id && (form.kind === "email" || form.kind === "calendar") && (
          <div className="rounded-[12px] bg-ink/5 p-3 text-sm">
            <div className="font-medium text-ink">{t("Connexion OAuth2 (Google / Microsoft)")}</div>
            <p className="mt-1 text-xs text-ink-2">{t("Enregistrez d'abord le client_id et le client_secret, puis connectez-vous : Wroom ouvre le navigateur et récupère le refresh_token automatiquement. Pour Microsoft, ajoutez http://localhost comme URI de redirection dans l'application Azure.")}</p>
            <div className="mt-2 flex flex-wrap items-center gap-2">
              <Button size="sm" variant="secondary" icon={<Globe className="size-3.5" />} loading={oauthBusy === "google"} disabled={!!oauthBusy} onClick={() => void oauth("google")}>
                {t("Se connecter avec Google")}
              </Button>
              <Button size="sm" variant="secondary" icon={<Globe className="size-3.5" />} loading={oauthBusy === "microsoft"} disabled={!!oauthBusy} onClick={() => void oauth("microsoft")}>
                {t("Se connecter avec Microsoft")}
              </Button>
            </div>
          </div>
        )}
        <label className="flex items-center gap-2 text-sm text-ink-2">
          <Switch label={t("Activé")} checked={form.enabled} onChange={(v) => setForm({ ...form, enabled: v })} />
          {t("Connecteur activé")}
        </label>
      </div>
    </Dialog>
  );
}

interface McpForm {
  id?: string;
  label: string;
  transport: string;
  url: string;
  command: string;
  args: string;
  env: string;
  headers: string;
  enabled: boolean;
}

const EMPTY_MCP: McpForm = { label: "", transport: "http", url: "", command: "", args: "", env: "", headers: "", enabled: true };

function McpDialog({ open, initial, onClose, onSaved }: { open: boolean; initial: McpForm; onClose: () => void; onSaved: () => void }) {
  const [form, setForm] = useState<McpForm>(initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (open) {
      setForm(initial);
      setError(null);
    }
  }, [open, initial]);

  const save = async () => {
    if (!form.label.trim()) {
      setError(t("Le nom est requis."));
      return;
    }
    let args: unknown = [];
    if (form.args.trim()) {
      try {
        args = JSON.parse(form.args);
      } catch {
        args = form.args.split(/\s+/).filter(Boolean);
      }
    }
    let env: unknown = {};
    if (form.env.trim()) {
      try {
        env = JSON.parse(form.env);
      } catch {
        setError(t("Le champ env doit être un objet JSON."));
        return;
      }
    }
    let headers: unknown = undefined;
    if (form.headers.trim()) {
      try {
        headers = JSON.parse(form.headers);
      } catch {
        setError(t("Le champ headers doit être un objet JSON."));
        return;
      }
    } else if (!form.id) {
      headers = {};
    }
    setBusy(true);
    try {
      const res = await call<{ id: string; tools?: number; error?: string }>("mcpServer.save", {
        id: form.id,
        label: form.label.trim(),
        transport: form.transport,
        url: form.url.trim() || undefined,
        command: form.command.trim() || undefined,
        args,
        env,
        headers,
        enabled: form.enabled,
      });
      if (res.error) pushToast({ tone: "attention", title: t("Serveur enregistré, mais outils indisponibles"), body: res.error }, 7000);
      else pushToast({ tone: "ok", title: t("Serveur MCP enregistré"), body: `${res.tools ?? 0} ${t("outil(s) découvert(s)")}` }, 4000);
      onSaved();
      onClose();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={form.id ? t("Modifier le serveur MCP") : t("Nouveau serveur MCP")}
      width={560}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>{t("Annuler")}</Button>
          <Button variant="primary" loading={busy} onClick={() => void save()}>{t("Enregistrer")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <Field label={t("Nom")} htmlFor="mcp-label">
          <TextInput id="mcp-label" value={form.label} onChange={(e) => setForm({ ...form, label: e.target.value })} placeholder="Mon serveur MCP" />
        </Field>
        <Field label={t("Transport")} htmlFor="mcp-transport">
          <select id="mcp-transport" value={form.transport} onChange={(e) => setForm({ ...form, transport: e.target.value })} className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink">
            <option value="http">{t("HTTP (JSON-RPC)")}</option>
            <option value="stdio">{t("stdio (commande locale)")}</option>
          </select>
        </Field>
        {form.transport === "http" ? (
          <>
            <Field label={t("URL du serveur MCP")} htmlFor="mcp-url">
              <TextInput id="mcp-url" value={form.url} onChange={(e) => setForm({ ...form, url: e.target.value })} placeholder="http://127.0.0.1:47821/mcp" />
            </Field>
            <Field label={t("En-têtes HTTP (objet JSON, secrets stockés au trousseau)")} htmlFor="mcp-headers">
              <TextInput id="mcp-headers" type="password" value={form.headers} onChange={(e) => setForm({ ...form, headers: e.target.value })} placeholder='{"Authorization": "Bearer wsk_…"}' autoComplete="off" />
            </Field>
          </>
        ) : (
          <>
            <Field label={t("Commande")} htmlFor="mcp-cmd">
              <TextInput id="mcp-cmd" value={form.command} onChange={(e) => setForm({ ...form, command: e.target.value })} placeholder="npx" />
            </Field>
            <Field label={t("Arguments (tableau JSON ou séparés par des espaces)")} htmlFor="mcp-args">
              <TextInput id="mcp-args" value={form.args} onChange={(e) => setForm({ ...form, args: e.target.value })} placeholder='["-y", "@modelcontextprotocol/server-filesystem", "/tmp"]' />
            </Field>
            <Field label={t("Variables d'environnement (objet JSON ; les clés sensibles vont au trousseau)")} htmlFor="mcp-env">
              <TextInput id="mcp-env" value={form.env} onChange={(e) => setForm({ ...form, env: e.target.value })} placeholder='{"KEY": "value"}' />
            </Field>
          </>
        )}
        <label className="flex items-center gap-2 text-sm text-ink-2">
          <Switch label={t("Activé")} checked={form.enabled} onChange={(v) => setForm({ ...form, enabled: v })} />
          {t("Serveur activé")}
        </label>
        {error && <p className="text-sm text-danger-ink" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}

interface SkillForm {
  name: string;
  description: string;
  language: string;
  code: string;
}

const EMPTY_SKILL: SkillForm = { name: "", description: "", language: "bash", code: "#!/usr/bin/env bash\n# SKILL_INPUT contient l'entrée fournie par l'agent\necho \"$SKILL_INPUT\"\n" };

function SkillDialog({ open, onClose, onSaved }: { open: boolean; onClose: () => void; onSaved: () => void }) {
  const [form, setForm] = useState<SkillForm>(EMPTY_SKILL);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (open) {
      setForm(EMPTY_SKILL);
      setError(null);
    }
  }, [open]);

  const save = async () => {
    setBusy(true);
    try {
      await call("skill.save", { name: form.name, description: form.description, language: form.language, code: form.code });
      pushToast({ tone: "ok", title: t("Outil personnalisé créé") }, 2500);
      onSaved();
      onClose();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={t("Nouvel outil personnalisé")}
      width={600}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>{t("Annuler")}</Button>
          <Button variant="primary" loading={busy} onClick={() => void save()}>{t("Créer")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="text-sm text-ink-2">{t("Un outil personnalisé est un script exécuté dans la sandbox ; l'agent pourra l'appeler (soumis à approbation) et l'utilisateur peut aussi le gérer ici.")}</p>
        <Field label={t("Nom (a-z, 0-9, _)")} htmlFor="skill-name">
          <TextInput id="skill-name" value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} placeholder="resume_du_jour" />
        </Field>
        <Field label={t("Description")} htmlFor="skill-desc">
          <TextInput id="skill-desc" value={form.description} onChange={(e) => setForm({ ...form, description: e.target.value })} placeholder={t("Ce que fait l'outil")} />
        </Field>
        <Field label={t("Langage")} htmlFor="skill-lang">
          <select id="skill-lang" value={form.language} onChange={(e) => setForm({ ...form, language: e.target.value })} className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink">
            <option value="bash">bash</option>
            <option value="python">python</option>
            <option value="procedure">{t("Procédure (contexte agent, non exécutée)")}</option>
          </select>
        </Field>
        <Field label={t("Code (l'entrée est dans SKILL_INPUT)")} htmlFor="skill-code">
          <textarea id="skill-code" rows={9} value={form.code} onChange={(e) => setForm({ ...form, code: e.target.value })} spellCheck={false} className="w-full rounded-[12px] border border-line-strong bg-surface px-3 py-2 font-mono text-xs text-ink focus:outline-none focus-visible:ring-2 focus-visible:ring-accent" />
        </Field>
        {error && <p className="text-sm text-danger-ink" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}

function SkillDetailDialog({ skill, onClose }: { skill: SkillTool | null; onClose: () => void }) {
  if (!skill) return null;
  const used = skill.usageCount ?? 0;
  const rate = skillSuccessRate(skill);
  return (
    <Dialog
      open
      onClose={onClose}
      title={`skill_${skill.name}`}
      width={720}
      footer={<Button variant="primary" onClick={onClose}>{t("Fermer")}</Button>}
    >
      <div className="flex flex-col gap-3">
        <p className="text-sm text-ink-2">{skill.description}</p>
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <Pill tone={skill.source === "auto" ? "accent" : skill.source === "learned" ? "ok" : "neutral"}>{t(SKILL_SOURCE_LABEL[skill.source ?? "manual"] ?? "Manuel")}</Pill>
          <Pill tone={skill.enabled === false ? "attention" : "ok"}>{skill.enabled === false ? t("Désactivée") : t("Active")}</Pill>
          <span className="rounded bg-ink/5 px-2 py-1 font-mono text-ink-2">{skill.language}</span>
          <span className="rounded bg-ink/5 px-2 py-1 font-mono text-ink-2">{t("v{version}", { version: skill.version ?? 1 })}</span>
          <span className="rounded bg-ink/5 px-2 py-1 text-ink-2">{t("Utilisée {used} fois · {rate}% de réussite", { used, rate })}</span>
        </div>
        <div>
          <div className="text-sm font-medium text-ink">{skill.language === "procedure" ? t("Procédure réutilisable") : t("Code de l'outil")}</div>
          <pre className="scroll-area mt-1.5 max-h-80 overflow-auto whitespace-pre-wrap break-words rounded-[12px] bg-ink/5 p-3 font-mono text-xs leading-relaxed text-ink" data-selectable>{skill.code?.trim() || t("Aucune instruction enregistrée.")}</pre>
        </div>
      </div>
    </Dialog>
  );
}

function MemoryDialog({ open, initial, onClose, onSaved }: { open: boolean; initial: { id?: number; text: string; tags: string }; onClose: () => void; onSaved: () => void }) {
  const [form, setForm] = useState(initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      setForm(initial);
      setError(null);
    }
  }, [open, initial]);

  const save = async () => {
    if (!form.text.trim()) {
      setError(t("Le texte du souvenir est requis."));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      if (form.id) await call("memory.update", { id: form.id, text: form.text.trim(), tags: form.tags.trim() });
      else await call("memory.add", { text: form.text.trim(), tags: form.tags.trim() });
      pushToast({ tone: "ok", title: t("Souvenir enregistré") }, 2500);
      onSaved();
      onClose();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={form.id ? t("Modifier le souvenir") : t("Nouveau souvenir")}
      width={520}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>{t("Annuler")}</Button>
          <Button icon={<Save className="size-4" />} loading={busy} onClick={() => void save()}>{t("Enregistrer")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <Field label={t("Souvenir")} htmlFor="memory-text">
          <textarea id="memory-text" rows={5} value={form.text} onChange={(e) => setForm({ ...form, text: e.target.value })} className="w-full rounded-[12px] border border-line-strong bg-surface px-3 py-2 text-sm text-ink focus:outline-none focus-visible:ring-2 focus-visible:ring-accent" />
        </Field>
        <Field label={t("Tags (séparés par des virgules)")} htmlFor="memory-tags">
          <TextInput id="memory-tags" value={form.tags} onChange={(e) => setForm({ ...form, tags: e.target.value })} placeholder="préférences, travail…" />
        </Field>
        {error && <p className="text-sm text-danger-ink" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}

function RuntimeTab({ settings, onSettings }: { settings: AgentSettings | null; onSettings: (s: AgentSettings) => void }) {
  const api = useUi((s) => s.snap?.api);
  const providers = useUi((s) => s.snap?.providers) ?? [];
  const [browser, setBrowser] = useState<BrowserStatus | null>(null);
  const [voice, setVoice] = useState<VoiceStatus | null>(null);
  const [busyBrowser, setBusyBrowser] = useState(false);
  const [openUrl, setOpenUrl] = useState("https://example.com");
  const [ttsText, setTtsText] = useState("Bonjour, je suis Wroom.");
  const [listenText, setListenText] = useState("");
  const [busyVoice, setBusyVoice] = useState<string | null>(null);
  const [recording, setRecording] = useState(false);
  const recordingRef = useRef(false);
  const [draft, setDraft] = useState<AgentSettings | null>(settings);
  const [routing, setRouting] = useState<RoutingStatus | null>(null);
  const [ragStatus, setRagStatus] = useState<RagStatus | null>(null);
  const [usage, setUsage] = useState<{ total?: { count?: number; totalTokens?: number; costUsd?: number }; byModel?: { model?: string; count?: number; totalTokens?: number; costUsd?: number }[] } | null>(null);
  const [busyRag, setBusyRag] = useState(false);
  const [saving, setSaving] = useState(false);
  const loadRouting = useCallback(async () => {
    const [r, rag, u] = await Promise.all([
      call<RoutingStatus>("agent.routingStatus", {}, { quiet: true }).catch(() => null),
      call<RagStatus>("agent.ragStatus", {}, { quiet: true }).catch(() => null),
      call<{ total?: { count?: number; totalTokens?: number; costUsd?: number }; byModel?: { model?: string; count?: number; totalTokens?: number; costUsd?: number }[] }>("usage.summary", { days: 30 }, { quiet: true }).catch(() => null),
    ]);
    setRouting(r);
    setRagStatus(rag);
    setUsage(u);
  }, []);
  const indexRag = async () => {
    setBusyRag(true);
    try {
      const r = await call<{ indexed?: number; removed?: number; pending?: number; total?: number; embedded?: boolean }>("agent.ragIndex", { maxChunks: 120 });
      pushToast({
        tone: r.embedded || (r.indexed ?? 0) === 0 ? "ok" : "attention",
        title: t("Index vectoriel : {indexed} nouveau(x), {total} total", { indexed: r.indexed ?? 0, total: r.total ?? 0 }),
        body: (r.pending ?? 0) > 0 ? t("{count} chunk(s) en attente (relancez l'indexation).", { count: r.pending ?? 0 }) : undefined,
      }, 5000);
      await loadRouting();
    } catch {
      /* toast */
    } finally {
      setBusyRag(false);
    }
  };
  useEffect(() => {
    void loadRouting();
  }, [loadRouting, providers.length, settings?.modelRouting]);
  const [rotating, setRotating] = useState(false);
  const [backing, setBacking] = useState(false);
  const [downloadingModel, setDownloadingModel] = useState(false);
  const [downloadingPiper, setDownloadingPiper] = useState(false);
  const [tunnel, setTunnel] = useState<{ running: boolean; url?: string; kind?: string; note?: string; hasCloudflared?: boolean; hasTailscale?: boolean } | null>(null);
  const [busyTunnel, setBusyTunnel] = useState(false);
  const [service, setService] = useState<ServiceStatus | null>(null);
  const [busyService, setBusyService] = useState(false);
  const [backups, setBackups] = useState<{ name: string; bytes: number; modifiedAt: number; encrypted: boolean }[]>([]);
  const [passphrase, setPassphrase] = useState("");
  const [busyBackup, setBusyBackup] = useState<string | null>(null);
  const [restoreTarget, setRestoreTarget] = useState<string | null>(null);
  const [vault, setVault] = useState<{ enabled: boolean; lockedOnDisk?: boolean; note?: string } | null>(null);
  const [confirmRotate, setConfirmRotate] = useState(false);
  const [vaultPass, setVaultPass] = useState("");
  const [busyVault, setBusyVault] = useState(false);
  const [provStatus, setProvStatus] = useState<{ configured?: boolean; subject?: string | null } | null>(null);
  const [certPem, setCertPem] = useState("");
  const [keyPem, setKeyPem] = useState("");
  const [busyProv, setBusyProv] = useState(false);
  const [profileBusy, setProfileBusy] = useState<string | null>(null);

  useEffect(() => setDraft(settings), [settings]);

  const exportProfile = async (format: "zip" | "text") => {
    setProfileBusy(`export-${format}`);
    try {
      const r = await call<{ filename: string; mime: string; dataBase64?: string; text?: string }>("agent.profileExport", { format });
      const blob = format === "zip"
        ? new Blob([Uint8Array.from(atob(r.dataBase64 ?? ""), (c) => c.charCodeAt(0))], { type: r.mime })
        : new Blob([r.text ?? ""], { type: r.mime });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = r.filename;
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      pushToast({ tone: "ok", title: t("Profil exporté"), body: r.filename }, 3000);
    } catch {
      /* toast */
    } finally {
      setProfileBusy(null);
    }
  };

  const importProfileFile = async (file: File) => {
    setProfileBusy("import");
    try {
      const dataBase64 = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result).split(",")[1] ?? "");
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(file);
      });
      const r = await call<{ imported: string[]; skipped: string[]; settings: AgentSettings }>("agent.profileImport", { filename: file.name, dataBase64 });
      onSettings(r.settings);
      setDraft(r.settings);
      pushToast({
        tone: "ok",
        title: t("Profil importé : {files}", { files: r.imported.join(", ") }),
        body: r.skipped.length ? t("Fichier(s) ignoré(s) : {files}", { files: r.skipped.join(", ") }) : undefined,
      }, 5000);
    } catch {
      /* toast */
    } finally {
      setProfileBusy(null);
    }
  };

  const copyText = (text: string, label: string) => {
    void navigator.clipboard.writeText(text).then(
      () => pushToast({ tone: "ok", title: label }, 2500),
      () => pushToast({ tone: "danger", title: t("Copie impossible") }, 4000),
    );
  };

  const rotateSecret = async () => {
    setRotating(true);
    try {
      await call("agent.rotateWebhookSecret", {});
      const next = await call<AgentSettings>("agent.settings", {}, { quiet: true });
      onSettings(next);
      setDraft(next);
      pushToast({ tone: "ok", title: t("Secret webhook renouvelé") }, 3000);
    } catch {
      // toast
    } finally {
      setRotating(false);
    }
  };

  const backupDb = async () => {
    setBacking(true);
    try {
      const r = await call<{ path: string; bytes: number }>("agent.backup");
      pushToast({ tone: "ok", title: t("Base agent sauvegardée"), body: r.path }, 6000);
    } catch {
      // toast
    } finally {
      setBacking(false);
    }
  };

  const downloadPiper = async () => {
    setDownloadingPiper(true);
    pushToast({ tone: "info", title: t("Installation de Piper + voix française (~85 Mo)…") }, 4000);
    try {
      await call("voice.downloadPiper", {});
      pushToast({ tone: "ok", title: t("Piper et voix française installés") }, 3500);
      await refresh();
    } catch {
      // toast
    } finally {
      setDownloadingPiper(false);
    }
  };

  const downloadModel = async () => {
    setDownloadingModel(true);
    pushToast({ tone: "info", title: t("Téléchargement du modèle Whisper (142 Mo)…") }, 4000);
    try {
      await call("voice.downloadModel", {});
      pushToast({ tone: "ok", title: t("Modèle Whisper installé") }, 3500);
      await refresh();
    } catch {
      // toast
    } finally {
      setDownloadingModel(false);
    }
  };

  const refresh = useCallback(async () => {
    call<BrowserStatus>("browser.status", {}, { quiet: true }).then(setBrowser, () => undefined);
    call<VoiceStatus>("voice.status", {}, { quiet: true }).then(setVoice, () => undefined);
    call<ServiceStatus>("agent.serviceStatus", {}, { quiet: true }).then(setService, () => undefined);
    call<{ items: { name: string; bytes: number; modifiedAt: number; encrypted: boolean }[] }>("agent.backupList", {}, { quiet: true })
      .then((r) => setBackups(r.items ?? []), () => undefined);
    call<{ enabled: boolean; lockedOnDisk?: boolean; note?: string }>("vault.status", {}, { quiet: true })
      .then(setVault, () => undefined);
    call<{ configured?: boolean; subject?: string | null }>("provenance.status", {}, { quiet: true })
      .then(setProvStatus, () => undefined);
  }, []);
  const saveCertificate = async () => {
    setBusyProv(true);
    try {
      const st = await call<{ configured?: boolean; subject?: string | null }>("provenance.setCertificate", { certPem, keyPem });
      setProvStatus(st);
      setCertPem("");
      setKeyPem("");
      pushToast({ tone: "ok", title: t("Certificat C2PA installé : les prochains médias seront signés.") }, 5000);
    } catch {
      /* toast */
    } finally {
      setBusyProv(false);
    }
  };
  const clearCertificate = async () => {
    setBusyProv(true);
    try {
      const st = await call<{ configured?: boolean }>("provenance.clearCertificate", {});
      setProvStatus(st);
      pushToast({ tone: "ok", title: t("Certificat C2PA retiré") }, 3000);
    } catch {
      /* toast */
    } finally {
      setBusyProv(false);
    }
  };
  const verifyBackup = async (name: string) => {
    try {
      const r = await call<{ ok: boolean; entries: number; workspaceFiles: number }>("agent.backupVerify", { name }, { quiet: true });
      pushToast({ tone: "ok", title: t("Sauvegarde vérifiée ({count} entrées, {ws} fichiers workspace)", { count: r.entries, ws: r.workspaceFiles }) }, 4000);
    } catch {
      /* toast */
    }
  };
  const rotateKeys = async () => {
    setBusyVault(true);
    try {
      await call("vault.rotateKeys", {});
      pushToast({ tone: "ok", title: t("Clés de chiffrement renouvelées (agent.db + workspace)"), body: t("Pensez à exporter une nouvelle clé de récupération dans Diagnostics.") }, 6500);
    } catch {
      /* toast */
    } finally {
      setBusyVault(false);
    }
  };
  const enableVault = async () => {
    if (vaultPass.trim().length < 8) {
      pushToast({ tone: "danger", title: t("Le mot de passe du coffre doit contenir au moins 8 caractères.") }, 5000);
      return;
    }
    setBusyVault(true);
    try {
      const st = await call<{ enabled: boolean }>("vault.enable", { passphrase: vaultPass.trim() });
      setVault(st);
      setVaultPass("");
      pushToast({ tone: "ok", title: t("Chiffrement au repos activé : agent.db et workspace seront chiffrés à la fermeture.") }, 5000);
    } catch {
      /* toast */
    } finally {
      setBusyVault(false);
    }
  };
  const disableVault = async () => {
    setBusyVault(true);
    try {
      const st = await call<{ enabled: boolean }>("vault.disable", {});
      setVault(st);
      pushToast({ tone: "ok", title: t("Chiffrement au repos désactivé") }, 3000);
    } catch {
      /* toast */
    } finally {
      setBusyVault(false);
    }
  };

  const createBackup = async () => {
    setBusyBackup("create");
    try {
      const r = await call<{ backup: { name: string; encrypted: boolean } }>("agent.backupCreate", {});
      pushToast({ tone: "ok", title: t("Sauvegarde complète créée"), body: r.backup.name }, 4000);
      await refresh();
    } catch {
      /* toast */
    } finally {
      setBusyBackup(null);
    }
  };
  const savePassphrase = async (clear: boolean) => {
    if (!clear && passphrase.trim().length < 8) {
      pushToast({ tone: "danger", title: t("Le mot de passe doit contenir au moins 8 caractères.") }, 4000);
      return;
    }
    setBusyBackup("passphrase");
    try {
      await call("agent.setBackupPassphrase", { passphrase: clear ? "" : passphrase.trim() });
      setPassphrase("");
      pushToast({ tone: "ok", title: clear ? t("Mot de passe de sauvegarde effacé") : t("Mot de passe de sauvegarde défini") }, 3000);
      const next = await call<AgentSettings>("agent.settings", {}, { quiet: true });
      onSettings(next);
      setDraft(next);
    } catch {
      /* toast */
    } finally {
      setBusyBackup(null);
    }
  };
  const runSelfTest = async () => {
    setBusyBackup("selftest");
    try {
      const r = await call<{ ok: boolean; items: { name: string; ok: boolean; detail: string; critical?: boolean }[] }>("agent.selfTest", {});
      const passed = r.items.filter((i) => i.ok).length;
      const failed = r.items.filter((i) => !i.ok).map((i) => `${i.name}: ${i.detail}`).join(" · ");
      pushToast({ tone: r.ok ? "ok" : "attention", title: t("Auto-test : {passed}/{total} contrôles OK", { passed, total: r.items.length }), body: failed || undefined }, 7000);
    } catch {
      /* toast */
    } finally {
      setBusyBackup(null);
    }
  };
  const restoreBackup = async (name: string) => {
    setRestoreTarget(null);
    setBusyBackup("restore");
    try {
      const r = await call<{ message?: string }>("agent.backupRestore", { name });
      pushToast({ tone: "ok", title: t("Restauration préparée"), body: r.message }, 8000);
    } catch {
      /* toast */
    } finally {
      setBusyBackup(null);
    }
  };

  const installService = async () => {
    setBusyService(true);
    try {
      const r = await call<{ message?: string; status?: ServiceStatus }>("agent.serviceInstall", {});
      if (r.status) setService(r.status);
      pushToast({ tone: "ok", title: t("Service 24/7 activé"), body: r.message }, 7000);
    } catch (e) {
      pushToast({ tone: "danger", title: (e as Error).message }, 7000);
    } finally {
      setBusyService(false);
    }
  };
  const uninstallService = async () => {
    setBusyService(true);
    try {
      const r = await call<{ message?: string; status?: ServiceStatus }>("agent.serviceUninstall", {});
      if (r.status) setService(r.status);
      pushToast({ tone: "ok", title: t("Service 24/7 désactivé"), body: r.message }, 4000);
    } catch (e) {
      pushToast({ tone: "danger", title: (e as Error).message }, 7000);
    } finally {
      setBusyService(false);
    }
  };

  useEffect(() => {
    void refresh();
    call<{ running: boolean; url?: string; kind?: string; note?: string; hasCloudflared?: boolean; hasTailscale?: boolean }>("tunnel.status", {}, { quiet: true }).then(setTunnel, () => undefined);
  }, [refresh]);

  useEffect(
    () => () => {
      if (recordingRef.current) {
        recordingRef.current = false;
        void call("voice.recordCancel", {}, { quiet: true }).catch(() => undefined);
      }
    },
    [],
  );

  const startTunnel = async () => {
    setBusyTunnel(true);
    try {
      const r = await call<{ url: string; kind: string; note?: string }>("tunnel.start", {});
      pushToast({ tone: "ok", title: t("Tunnel public actif"), body: r.url }, 6000);
    } catch (e) {
      pushToast({ tone: "danger", title: (e as Error).message }, 7000);
    } finally {
      setBusyTunnel(false);
      call<{ running: boolean; url?: string; kind?: string; note?: string; hasCloudflared?: boolean; hasTailscale?: boolean }>("tunnel.status", {}, { quiet: true }).then(setTunnel, () => undefined);
    }
  };
  const stopTunnel = async () => {
    setBusyTunnel(true);
    await call("tunnel.stop", {}, { quiet: true }).catch(() => undefined);
    setBusyTunnel(false);
    call<{ running: boolean }>("tunnel.status", {}, { quiet: true }).then(setTunnel, () => undefined);
  };

  const startBrowser = async () => {
    setBusyBrowser(true);
    try {
      await call("browser.start", {});
      await refresh();
    } catch {
      // toast
    } finally {
      setBusyBrowser(false);
    }
  };
  const toggleBrowserPause = async () => {
    setBusyBrowser(true);
    try {
      await call(browser?.paused ? "browser.resume" : "browser.pause", {}, { quiet: true });
      await refresh();
    } catch {
      // toast
    } finally {
      setBusyBrowser(false);
    }
  };
  const stopBrowser = async () => {
    setBusyBrowser(true);
    await call("browser.stop", {}, { quiet: true }).catch(() => undefined);
    setBusyBrowser(false);
    void refresh();
  };
  const openPage = async () => {
    setBusyBrowser(true);
    try {
      await call("browser.open", { url: openUrl });
      await refresh();
    } catch {
      // toast
    } finally {
      setBusyBrowser(false);
    }
  };
  const openVisible = async () => {
    setBusyBrowser(true);
    try {
      await call("browser.start", { visible: true, url: openUrl });
      await refresh();
    } catch {
      // toast
    } finally {
      setBusyBrowser(false);
    }
  };
  const speak = async () => {
    setBusyVoice("speak");
    try {
      await call("voice.speak", { text: ttsText });
    } catch {
      // toast
    } finally {
      setBusyVoice(null);
    }
  };
  const toggleListen = async () => {
    if (busyVoice === "listen") return;
    if (!recording) {
      try {
        await call("voice.recordStart", {});
        recordingRef.current = true;
        setRecording(true);
        setListenText("");
        pushToast({ tone: "info", title: t("Dictée activée — parlez, puis cliquez sur « Désactiver la dictée ».") }, 3500);
      } catch (e) {
        pushToast({ tone: "danger", title: (e as Error).message }, 6000);
      }
      return;
    }
    recordingRef.current = false;
    setRecording(false);
    setBusyVoice("listen");
    try {
      const r = await call<{ text: string }>("voice.recordStop", {}, { quiet: true });
      setListenText(r.text);
    } catch (e) {
      pushToast({ tone: "danger", title: (e as Error).message }, 6000);
    } finally {
      setBusyVoice(null);
    }
  };

  const saveSettings = async () => {
    if (!draft || !settings) return;
    setSaving(true);
    try {
      let latest = settings;
      for (const key of Object.keys(draft) as (keyof AgentSettings)[]) {
        if (key === "inboundWebhookSecret" || key === "egressProxyUrl" || key === "egressProxyRunning" || key === "userLat" || key === "userLon" || key === "userLocationSource") continue;
        if (String(draft[key]) !== String(settings[key])) {
          latest = await call<AgentSettings>("agent.settingsSet", { key, value: draft[key] }, { quiet: true });
        }
      }
      onSettings(latest);
      void loadRouting();
      pushToast({ tone: "ok", title: t("Réglages agent enregistrés") }, 2500);
    } catch (e) {
      pushToast({ tone: "danger", title: (e as Error).message }, 6000);
    } finally {
      setSaving(false);
    }
  };

  const webhookUrl = settings && api ? `http://${api.access === "lan" ? location.hostname : "127.0.0.1"}:${api.port}/v1/hooks/${settings.inboundWebhookSecret}` : "";
  const pwaUrl = settings && api ? `http://${api.access === "lan" ? location.hostname : "127.0.0.1"}:${api.port}/app` : "";

  return (
    <>
    <div className="flex flex-col gap-4">
      <section className="glass-card rounded-lg p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-md font-semibold text-ink">{t("Navigateur piloté (Chromium / CDP)")}</h2>
            <p className="mt-1 text-sm text-ink-2">{t("Navigateur isolé avec profil persistant : l'agent navigue, lit la page, clique, saisit et capture des écrans. Le mode « Fenêtre visible » ouvre Chromium à l'écran pour une prise en main manuelle pendant que l'agent pilote le même navigateur.")}</p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {browser?.paused && <Pill tone="attention">{t("Agent en pause")}</Pill>}
            {browser?.visible && <Pill tone="attention">{t("Fenêtre visible")}</Pill>}
            <Pill tone={browser?.running ? "ok" : "neutral"} icon={browser?.running ? <CheckCircle2 className="size-3.5" aria-hidden /> : <XCircle className="size-3.5" aria-hidden />}>{browser?.running ? t("En cours") : t("Arrêté")}</Pill>
          </div>
        </div>
        <div className="mt-3 flex flex-wrap items-center gap-2 text-sm text-ink-2">
          {browser?.browser && <span>{browser.browser}</span>}
          <span className="font-mono text-xs">port {browser?.port ?? "—"}</span>
          {browser?.url && <span className="truncate font-mono text-xs text-ink-3">{browser.title ? `${browser.title} — ` : ""}{browser.url}</span>}
        </div>
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <Button size="sm" icon={<Play className="size-3.5" />} loading={busyBrowser && !browser?.running} disabled={!!browser?.running} onClick={() => void startBrowser()}>{t("Démarrer")}</Button>
          <Button size="sm" variant={browser?.paused ? "primary" : "ghost"} disabled={!browser?.running} loading={busyBrowser} onClick={() => void toggleBrowserPause()}>{browser?.paused ? t("Reprendre l'agent") : t("Mettre en pause (prise en main)")}</Button>
          <Button size="sm" variant="ghost" disabled={!browser?.running} onClick={() => void stopBrowser()}>{t("Arrêter")}</Button>
          <Button size="sm" variant="ghost" icon={<RefreshCw className="size-3.5" />} onClick={() => void refresh()}>{t("Actualiser")}</Button>
          <div className="flex min-w-[260px] flex-1 flex-wrap items-center gap-2">
            <TextInput value={openUrl} onChange={(e) => setOpenUrl(e.target.value)} placeholder="https://…" className="h-9 min-w-[160px] flex-1" />
            <Button size="sm" variant="secondary" icon={<Globe className="size-3.5" />} loading={busyBrowser} onClick={() => void openPage()}>{t("Ouvrir")}</Button>
            <Button size="sm" variant="ghost" loading={busyBrowser} onClick={() => void openVisible()} title={t("Ouvrir Chromium dans une fenêtre visible pour prendre la main ; l'agent continue de piloter le même navigateur.")}>{t("Fenêtre visible")}</Button>
          </div>
        </div>
        {!browser?.binary && <p className="mt-2 text-sm text-danger-ink">{t("Chromium introuvable : installez chromium (pacman -S chromium).")}</p>}
      </section>

      <section className="glass-card rounded-lg p-5">
        <h2 className="text-md font-semibold text-ink">{t("Voix locale (whisper.cpp + espeak-ng / Piper)")}</h2>
        <p className="mt-1 text-sm text-ink-2">{t("Transcription locale via whisper.cpp et synthèse vocale via espeak-ng ou Piper. Le modèle Whisper par défaut est attendu dans le dossier de données Wroom.")}</p>
        <div className="mt-3 flex flex-wrap gap-2 text-xs">
          <Pill tone={voice?.whisperBinary ? "ok" : "neutral"}>{`whisper: ${voice?.whisperBinary ?? "absent"}`}</Pill>
          <Pill tone={voice?.modelPath ? "ok" : "attention"}>{voice?.modelPath ? t("modèle prêt") : t("modèle manquant")}</Pill>
          <Pill tone={voice?.ttsBinary ? "ok" : "neutral"}>{`TTS: ${voice?.ttsBinary ?? "absent"}`}</Pill>
          <Pill tone={voice?.canSpeakPiper ? "ok" : "neutral"}>{voice?.canSpeakPiper ? t("voix neuronale Piper prête") : "Piper: absent"}</Pill>
          <Pill tone={voice?.recorderBinary ? "ok" : "neutral"}>{`micro: ${voice?.recorderBinary ?? "absent"}`}</Pill>
          <Pill tone={voice?.bargeInAvailable ? "ok" : "neutral"}>{voice?.bargeInAvailable ? t("barge-in prêt (micro + whisper)") : t("barge-in indisponible (micro/whisper)")}</Pill>
        </div>
        {!voice?.modelPath && (
          <div className="mt-2 flex flex-wrap items-center gap-2 text-xs text-ink-3">
            <span className="break-all">{t("Modèle attendu :")} <code>{voice?.defaultModelPath}</code></span>
            <Button size="sm" variant="secondary" icon={<Download className="size-3.5" />} loading={downloadingModel} onClick={() => void downloadModel()}>
              {t("Télécharger ggml-base.bin (142 Mo)")}
            </Button>
          </div>
        )}
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <TextInput value={ttsText} onChange={(e) => setTtsText(e.target.value)} className="h-9 min-w-[220px] flex-1" placeholder={t("Texte à lire à voix haute")} />
          <Button size="sm" icon={<Volume2 className="size-3.5" />} loading={busyVoice === "speak"} onClick={() => void speak()}>{t("Lire")}</Button>
          <Button
            size="sm"
            variant={recording ? "danger" : "secondary"}
            icon={<Mic className="size-3.5" />}
            loading={busyVoice === "listen"}
            disabled={busyVoice === "listen"}
            onClick={() => void toggleListen()}
          >
            {busyVoice === "listen" ? t("Transcription…") : recording ? t("Désactiver la dictée") : t("Activer la dictée")}
          </Button>
        </div>
        {!voice?.canSpeakPiper && (
          <div className="mt-2 flex flex-wrap items-center gap-2 text-xs text-ink-3">
            <span>{t("Voix neuronale Piper (français, ~85 Mo) :")}</span>
            <Button size="sm" variant="secondary" icon={<Download className="size-3.5" />} loading={downloadingPiper} onClick={() => void downloadPiper()}>
              {t("Installer Piper + voix française")}
            </Button>
          </div>
        )}
        {listenText && <p className="mt-2 rounded-[10px] bg-ink/5 px-3 py-2 text-sm text-ink">{listenText}</p>}
      </section>

      <section className="glass-card rounded-lg p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-md font-semibold text-ink">{t("Service 24/7 en arrière-plan")}</h2>
            <p className="mt-1 text-sm text-ink-2">{t("Service systemd utilisateur (Wroom --background, fenêtre masquée) : l'agent, les automatisations, le heartbeat et les webhooks continuent de tourner même quand la fenêtre est fermée, et redémarrent à l'ouverture de session. Relancez Wroom ou exécutez « wroom --background » pour basculer immédiatement.")}</p>
          </div>
          <div className="flex shrink-0 flex-wrap items-center gap-2">
            {service?.installed && <Pill tone="ok">{service?.enabled ? t("Activé au démarrage") : t("Installé")}</Pill>}
            {service?.active && <Pill tone="ok">{t("En cours")}</Pill>}
            {service?.background && <Pill tone="neutral">{t("Mode service")}</Pill>}
            {service?.installed ? (
              <Button size="sm" variant="ghost" loading={busyService} onClick={() => void uninstallService()}>{t("Désactiver le service")}</Button>
            ) : (
              <Button size="sm" loading={busyService} onClick={() => void installService()}>{t("Activer le service 24/7")}</Button>
            )}
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-3.5" />} onClick={() => void refresh()}>{t("Actualiser")}</Button>
          </div>
        </div>
        {service?.unitPath && <p className="mt-2 break-all font-mono text-xs text-ink-3">{service.unitPath}</p>}
      </section>

      <section className="glass-card rounded-lg p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-md font-semibold text-ink">{t("Chiffrement continu au repos (SQLCipher AES-256)")}</h2>
            <p className="mt-1 text-sm text-ink-2">{t("agent.db et le workspace sont chiffrés en continu sur disque (SQLCipher AES-256, clés au trousseau système). Le workspace de travail est monté dans un dossier mémoire tmpfs et synchronisé en continu vers la base chiffrée ; aucun fichier workspace en clair n'est écrit sur disque.")}</p>
          </div>
          <div className="flex shrink-0 flex-wrap items-center gap-2">
            <Pill tone="ok">{t("Chiffrement continu actif")}</Pill>
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-3.5" />} loading={busyVault} onClick={() => setConfirmRotate(true)}>{t("Renouveler les clés de chiffrement")}</Button>
          </div>
        </div>
        {vault?.note && <p className="mt-2 text-xs text-ink-3">{t(vault.note)}</p>}
      </section>

      <section className="glass-card rounded-lg p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-md font-semibold text-ink">{t("Signature C2PA des médias (certificat utilisateur)")}</h2>
            <p className="mt-1 text-sm text-ink-2">{t("Fournissez un certificat X.509 et sa clé privée PEM : chaque média généré reçoit un manifeste de provenance signé (openssl SHA-256) vérifiable.")}</p>
          </div>
          <div className="flex shrink-0 flex-wrap items-center gap-2">
            <Pill tone={provStatus?.configured ? "ok" : "neutral"}>{provStatus?.configured ? t("Signature active") : t("Non configurée")}</Pill>
            {provStatus?.configured && <Button size="sm" variant="ghost" loading={busyProv} onClick={() => void clearCertificate()}>{t("Retirer")}</Button>}
          </div>
        </div>
        {provStatus?.subject && <p className="mt-2 break-all font-mono text-xs text-ink-3">{provStatus.subject}</p>}
        <div className="mt-3 grid grid-cols-1 gap-2 md:grid-cols-2">
          <textarea value={certPem} onChange={(e) => setCertPem(e.target.value)} rows={4} placeholder={t("Certificat X.509 (PEM)")} aria-label={t("Certificat X.509 (PEM)")} className="w-full rounded-[10px] border border-line-strong bg-surface px-3 py-2 font-mono text-xs text-ink focus:outline-none" />
          <textarea value={keyPem} onChange={(e) => setKeyPem(e.target.value)} rows={4} placeholder={t("Clé privée (PEM)")} aria-label={t("Clé privée (PEM)")} className="w-full rounded-[10px] border border-line-strong bg-surface px-3 py-2 font-mono text-xs text-ink focus:outline-none" />
        </div>
        <div className="mt-2 flex justify-end">
          <Button size="sm" variant="secondary" icon={<Save className="size-3.5" />} loading={busyProv} disabled={!certPem.trim() || !keyPem.trim()} onClick={() => void saveCertificate()}>{t("Installer le certificat C2PA")}</Button>
        </div>
      </section>

      <section className="glass-card rounded-lg p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-md font-semibold text-ink">{t("Sauvegardes automatiques et restauration")}</h2>
            <p className="mt-1 text-sm text-ink-2">{t("Archive complète (state.json, agent.db et workspace) créée automatiquement selon l'intervalle configuré, avec rétention. Définissez un mot de passe pour chiffrer les archives en AES-256 (openssl). La restauration prépare les fichiers et s'applique au prochain redémarrage de Wroom.")}</p>
          </div>
          <div className="flex shrink-0 flex-wrap items-center gap-2">
            <Pill tone={draft?.backupHasPassphrase ? "ok" : "neutral"}>{draft?.backupHasPassphrase ? t("Chiffrement activé") : t("Sans chiffrement")}</Pill>
            <Button size="sm" variant="secondary" icon={<CheckCircle2 className="size-3.5" />} loading={busyBackup === "selftest"} onClick={() => void runSelfTest()}>{t("Auto-test")}</Button>
            <Button size="sm" icon={<Download className="size-3.5" />} loading={busyBackup === "create"} onClick={() => void createBackup()}>{t("Sauvegarder maintenant")}</Button>
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-3.5" />} onClick={() => void refresh()}>{t("Actualiser")}</Button>
          </div>
        </div>
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <TextInput
            type="password"
            value={passphrase}
            onChange={(e) => setPassphrase(e.target.value)}
            placeholder={t("Mot de passe de chiffrement (min. 8 caractères)")}
            aria-label={t("Mot de passe de chiffrement")}
            className="h-9 min-w-[220px] flex-1"
          />
          <Button size="sm" variant="secondary" icon={<Save className="size-3.5" />} loading={busyBackup === "passphrase"} onClick={() => void savePassphrase(false)}>{t("Définir le mot de passe")}</Button>
          {draft?.backupHasPassphrase && (
            <Button size="sm" variant="ghost" disabled={busyBackup === "passphrase"} onClick={() => void savePassphrase(true)}>{t("Effacer")}</Button>
          )}
        </div>
        {backups.length > 0 ? (
          <div className="mt-3 flex flex-col divide-y divide-line/60">
            {backups.slice(0, 8).map((b) => (
              <div key={b.name} className="flex flex-wrap items-center gap-3 py-2 text-sm">
                <div className="min-w-0 flex-1">
                  <div className="truncate font-mono text-xs text-ink">{b.name}</div>
                  <div className="text-xs text-ink-3">{new Date(b.modifiedAt).toLocaleString()} · {Math.max(1, Math.round(b.bytes / 1024))} Ko</div>
                </div>
                {b.encrypted && <Pill tone="ok">{t("Chiffrée")}</Pill>}
                <Button size="sm" variant="ghost" disabled={!!busyBackup} onClick={() => void verifyBackup(b.name)}>{t("Vérifier")}</Button>
                <Button size="sm" variant="ghost" disabled={!!busyBackup} onClick={() => setRestoreTarget(b.name)}>{t("Restaurer")}</Button>
              </div>
            ))}
          </div>
        ) : (
          <p className="mt-3 text-sm text-ink-3">{t("Aucune sauvegarde complète pour l'instant.")}</p>
        )}
      </section>

      {draft && (
        <section className="glass-card rounded-lg p-5">
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div>
              <h2 className="text-md font-semibold text-ink">{t("Réglages de l'agent")}</h2>
              <p className="mt-1 text-sm text-ink-2">{t("Limites d'exécution, proactivité, recherche web, embeddings, voix et webhook entrant.")}</p>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <Button size="sm" variant="secondary" icon={<Brain className="size-3.5" />} onClick={() => navigate("/settings/memory")}>{t("Mémoire")}</Button>
              <Button size="sm" icon={<Save className="size-3.5" />} loading={saving} onClick={() => void saveSettings()}>{t("Enregistrer")}</Button>
            </div>
          </div>
          <div className="mt-4 grid grid-cols-1 gap-3 md:grid-cols-2">
            <Field label={t("Étapes max par exécution (1–100)")} htmlFor="set-steps">
              <TextInput id="set-steps" type="number" min={1} max={100} value={draft.maxSteps} onChange={(e) => setDraft({ ...draft, maxSteps: Number(e.target.value) })} />
            </Field>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Proactivité (heartbeat)")}</div>
                <div className="text-xs text-ink-2">{t("L'agent examine périodiquement les objectifs actifs.")}</div>
              </div>
              <Switch label={t("Proactivité (heartbeat)")} checked={draft.heartbeatEnabled} onChange={(v) => setDraft({ ...draft, heartbeatEnabled: v })} />
            </div>
            <Field label={t("Intervalle heartbeat (minutes)")} htmlFor="set-hb-min">
              <TextInput id="set-hb-min" type="number" min={5} max={1440} value={draft.heartbeatIntervalMin} onChange={(e) => setDraft({ ...draft, heartbeatIntervalMin: Number(e.target.value) })} />
            </Field>
            <div className="grid grid-cols-2 gap-3">
              <Field label={t("Heures calmes (début)")} htmlFor="set-q-start">
                <TextInput id="set-q-start" value={draft.heartbeatQuietStart} onChange={(e) => setDraft({ ...draft, heartbeatQuietStart: e.target.value })} placeholder="22:00" />
              </Field>
              <Field label={t("Heures calmes (fin)")} htmlFor="set-q-end">
                <TextInput id="set-q-end" value={draft.heartbeatQuietEnd} onChange={(e) => setDraft({ ...draft, heartbeatQuietEnd: e.target.value })} placeholder="08:00" />
              </Field>
            </div>
            <Field label={t("URL SearXNG (optionnelle, sinon DuckDuckGo)")} htmlFor="set-searx">
              <TextInput id="set-searx" value={draft.searxUrl} onChange={(e) => setDraft({ ...draft, searxUrl: e.target.value })} placeholder="http://127.0.0.1:8888" />
            </Field>
            <Field label={t("Modèle d'embeddings Ollama")} htmlFor="set-emb">
              <TextInput id="set-emb" value={draft.embeddingModel} onChange={(e) => setDraft({ ...draft, embeddingModel: e.target.value })} placeholder="nomic-embed-text" />
            </Field>
            <Field label={t("Modèle Whisper (chemin ggml)")} htmlFor="set-vmodel">
              <TextInput id="set-vmodel" value={draft.voiceModelPath} onChange={(e) => setDraft({ ...draft, voiceModelPath: e.target.value })} placeholder={voice?.defaultModelPath} />
            </Field>
            <Field label={t("Rétention globale (jours, 0 = illimité)")} htmlFor="set-retention">
              <TextInput id="set-retention" type="number" min={0} max={3650} value={draft.retentionDays} onChange={(e) => setDraft({ ...draft, retentionDays: Number(e.target.value) })} />
            </Field>
            <Field label={t("Rétention des messages (jours)")} htmlFor="set-retention-messages">
              <TextInput id="set-retention-messages" type="number" min={0} max={3650} value={draft.retentionMessagesDays ?? draft.retentionDays} onChange={(e) => setDraft({ ...draft, retentionMessagesDays: Number(e.target.value) })} />
            </Field>
            <Field label={t("Rétention de l'audit (jours)")} htmlFor="set-retention-audit">
              <TextInput id="set-retention-audit" type="number" min={0} max={3650} value={draft.retentionAuditDays ?? draft.retentionDays} onChange={(e) => setDraft({ ...draft, retentionAuditDays: Number(e.target.value) })} />
            </Field>
            <Field label={t("Rétention des exécutions (jours)")} htmlFor="set-retention-runs">
              <TextInput id="set-retention-runs" type="number" min={0} max={3650} value={draft.retentionRunsDays ?? draft.retentionDays} onChange={(e) => setDraft({ ...draft, retentionRunsDays: Number(e.target.value) })} />
            </Field>
            <Field label={t("Rétention des sauvegardes (jours)")} htmlFor="set-retention-backups">
              <TextInput id="set-retention-backups" type="number" min={1} max={365} value={draft.retentionBackupsDays ?? 14} onChange={(e) => setDraft({ ...draft, retentionBackupsDays: Number(e.target.value) })} />
            </Field>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Sauvegardes automatiques")}</div>
                <div className="text-xs text-ink-2">{t("Crée une archive complète périodique dans le dossier backups de Wroom.")}</div>
              </div>
              <Switch label={t("Sauvegardes automatiques")} checked={draft.autoBackup ?? true} onChange={(v) => setDraft({ ...draft, autoBackup: v })} />
            </div>
            <div className="grid grid-cols-2 gap-3">
              <Field label={t("Intervalle de sauvegarde (heures)")} htmlFor="set-backup-hours">
                <TextInput id="set-backup-hours" type="number" min={1} max={168} value={draft.backupIntervalHours ?? 24} onChange={(e) => setDraft({ ...draft, backupIntervalHours: Number(e.target.value) })} />
              </Field>
              <Field label={t("Rétention des sauvegardes (jours)")} htmlFor="set-backup-days">
                <TextInput id="set-backup-days" type="number" min={1} max={365} value={draft.backupRetentionDays ?? 14} onChange={(e) => setDraft({ ...draft, backupRetentionDays: Number(e.target.value) })} />
              </Field>
              <Field label={t("Nombre max de sauvegardes conservées")} htmlFor="set-backup-count">
                <TextInput id="set-backup-count" type="number" min={1} max={200} value={draft.backupMaxCount ?? 20} onChange={(e) => setDraft({ ...draft, backupMaxCount: Number(e.target.value) })} />
              </Field>
              <div className="flex items-end gap-3">
                <div className="flex-1">
                  <div className="text-sm font-medium text-ink">{t("Réparation automatique de agent.db")}</div>
                  <div className="text-xs text-ink-2">{t("Tente la dernière sauvegarde vérifiée au démarrage si la base est illisible.")}</div>
                </div>
                <Switch label={t("Réparation automatique de agent.db")} checked={draft.autoRepair ?? true} onChange={(v) => setDraft({ ...draft, autoRepair: v })} />
              </div>
              <div className="flex items-end gap-3">
                <div className="flex-1">
                  <div className="text-sm font-medium text-ink">{t("Points d'ancrage d'audit périodiques")}</div>
                  <div className="text-xs text-ink-2">{t("Écrit un checkpoint HMAC signé dans audit-checkpoints/.")}</div>
                </div>
                <Switch label={t("Points d'ancrage d'audit périodiques")} checked={draft.auditCheckpointEnabled ?? true} onChange={(v) => setDraft({ ...draft, auditCheckpointEnabled: v })} />
              </div>
              <Field label={t("Intervalle des points d'ancrage (heures)")} htmlFor="set-checkpoint-hours">
                <TextInput id="set-checkpoint-hours" type="number" min={1} max={720} value={draft.auditCheckpointIntervalHours ?? 24} onChange={(e) => setDraft({ ...draft, auditCheckpointIntervalHours: Number(e.target.value) })} />
              </Field>
            </div>
            <Field label={t("Modèle Piper (chemin .onnx, optionnel)")} htmlFor="set-piper">
              <TextInput id="set-piper" value={draft.voicePiperModel} onChange={(e) => setDraft({ ...draft, voicePiperModel: e.target.value })} />
            </Field>
            <Field label={t("Vitesse de la voix (0.5–2.0)")} htmlFor="set-rate">
              <TextInput id="set-rate" type="number" min={0.5} max={2} step={0.05} value={draft.voiceRate ?? "1.0"} onChange={(e) => setDraft({ ...draft, voiceRate: e.target.value })} />
            </Field>
            <Field label={t("Voix espeak (optionnelle, ex. fr+f3)")} htmlFor="set-voice-name" hint={t("Laissez vide pour utiliser la langue ; Piper utilise son propre modèle.")}>
              <TextInput id="set-voice-name" value={draft.voiceName ?? ""} onChange={(e) => setDraft({ ...draft, voiceName: e.target.value })} placeholder="fr+f3" />
            </Field>
            <Field label={t("Port CDP du navigateur")} htmlFor="set-port">
              <TextInput id="set-port" type="number" min={1024} max={65535} value={draft.browserPort} onChange={(e) => setDraft({ ...draft, browserPort: Number(e.target.value) })} />
            </Field>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Autoriser l'exécution sans sandbox")}</div>
                <div className="text-xs text-ink-2">{t("Déconseillé : utilisé seulement si bubblewrap est indisponible.")}</div>
              </div>
              <Switch label={t("Autoriser l'exécution sans sandbox")} checked={draft.allowUnsandboxed} onChange={(v) => setDraft({ ...draft, allowUnsandboxed: v })} />
            </div>
            <Field label={t("Grille tarifaire personnalisée (modèle=entrée,sortie USD/1M, une par ligne)")} htmlFor="set-pricing">
              <textarea id="set-pricing" value={draft.pricingOverrides ?? ""} onChange={(e) => setDraft({ ...draft, pricingOverrides: e.target.value })} rows={2} placeholder="gpt-4o-mini=0.15,0.60" className="w-full rounded-[10px] border border-line-strong bg-surface px-3 py-2 font-mono text-xs text-ink focus:outline-none" />
            </Field>
            <Field label={t("Budget de tokens par exécution (0 = illimité)")} htmlFor="set-tokens">
              <TextInput id="set-tokens" type="number" min={0} max={4000000} step={1000} value={draft.maxTokensPerRun} onChange={(e) => setDraft({ ...draft, maxTokensPerRun: Number(e.target.value) })} />
            </Field>
            <Field label={t("Budget de tokens par session (0 = illimité)")} htmlFor="set-session-tokens">
              <TextInput id="set-session-tokens" type="number" min={0} max={100000000} step={10000} value={draft.sessionMaxTokens ?? 0} onChange={(e) => setDraft({ ...draft, sessionMaxTokens: Number(e.target.value) })} />
            </Field>
            <Field label={t("Budget de coût par session en USD (0 = illimité)")} htmlFor="set-session-cost">
              <TextInput id="set-session-cost" type="number" min={0} max={100000} step={0.1} value={draft.sessionMaxCostUsd ?? 0} onChange={(e) => setDraft({ ...draft, sessionMaxCostUsd: Number(e.target.value) })} />
            </Field>
            <Field label={t("Taille max d'un fichier workspace (Mo)")} htmlFor="set-ws-file">
              <TextInput id="set-ws-file" type="number" min={1} max={4096} value={draft.workspaceMaxFileMb ?? 64} onChange={(e) => setDraft({ ...draft, workspaceMaxFileMb: Number(e.target.value) })} />
            </Field>
            <Field label={t("Taille max totale du workspace (Mo)")} htmlFor="set-ws-total">
              <TextInput id="set-ws-total" type="number" min={1} max={65536} value={draft.workspaceMaxTotalMb ?? 512} onChange={(e) => setDraft({ ...draft, workspaceMaxTotalMb: Number(e.target.value) })} />
            </Field>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Compactage automatique du contexte")}</div>
                <div className="text-xs text-ink-2">{t("Résume les anciens messages quand la conversation dépasse le seuil de tokens.")}</div>
              </div>
              <Switch label={t("Compactage automatique du contexte")} checked={draft.contextCompaction ?? true} onChange={(v) => setDraft({ ...draft, contextCompaction: v })} />
            </div>
            <Field label={t("Seuil de compactage (tokens)")} htmlFor="set-compact">
              <TextInput id="set-compact" type="number" min={4000} max={200000} step={1000} value={draft.contextMaxTokens ?? 24000} onChange={(e) => setDraft({ ...draft, contextMaxTokens: Number(e.target.value) })} />
            </Field>
            <Field label={t("Modèle utilitaire (réflexion, idées, compactage)")} htmlFor="set-utility">
              <select
                id="set-utility"
                value={draft.utilityModel ?? ""}
                onChange={(e) => setDraft({ ...draft, utilityModel: e.target.value })}
                className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink focus:outline-none"
              >
                <option value="">{t("Automatique")}</option>
                {providers.filter((p) => p.enabled).map((p) => {
                  const models = Array.from(new Set([p.chatModel, ...(p.availableModels ?? [])].filter(Boolean)));
                  return (
                    <optgroup key={p.id} label={p.label}>
                      {models.map((m) => <option key={`${p.id}|||${m}`} value={`${p.id}|||${m}`}>{m}</option>)}
                    </optgroup>
                  );
                })}
              </select>
            </Field>
            <Field label={t("Routage intelligent des modèles")} htmlFor="set-routing" hint={t("Automatique combine coût estimé, latence mesurée, échecs récents, circuit breaker et priorité locale. Manuel conserve l'ordre historique.")}>
              <select
                id="set-routing"
                value={draft.modelRouting ?? "auto"}
                onChange={(e) => setDraft({ ...draft, modelRouting: e.target.value })}
                className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink focus:outline-none"
              >
                <option value="auto">{t("Automatique (coût + latence + fiabilité)")}</option>
                <option value="cost">{t("Économique (coût en priorité)")}</option>
                <option value="latency">{t("Rapide (latence en priorité)")}</option>
                <option value="local">{t("Local d'abord (Ollama)")}</option>
                <option value="manual">{t("Manuel (ordre historique)")}</option>
              </select>
            </Field>
            {routing && routing.providers.length > 0 && (
              <div className="rounded-[12px] border border-line/70 bg-surface/50 p-3">
                <div className="flex items-center justify-between gap-2">
                  <div className="text-xs font-medium text-ink-2">{t("État du routage et circuit breaker")}</div>
                  <Button size="sm" variant="ghost" icon={<RefreshCw className="size-3.5" />} onClick={() => void loadRouting()}>{t("Actualiser")}</Button>
                </div>
                <ul className="mt-2 flex flex-col gap-1.5">
                  {routing.providers.map((p) => (
                    <li key={p.id} className="flex flex-wrap items-center gap-2 rounded-[8px] bg-ink/[0.03] px-2 py-1.5 text-xs">
                      <span className="inline-flex size-5 items-center justify-center rounded-full bg-ink/8 font-mono text-[10px] text-ink-2">{p.rank ?? "—"}</span>
                      <span className="font-medium text-ink">{p.label}</span>
                      <span className="font-mono text-[10px] text-ink-3">{p.model}</span>
                      <Pill tone={p.inCooldown ? "danger" : p.state === "error" ? "attention" : "ok"}>{p.inCooldown ? t("Pause circuit breaker") : p.state === "error" ? t("Erreur") : t("Prêt")}</Pill>
                      <span className="text-ink-3">{t("latence :")} {p.avgLatencyMs != null ? `${p.avgLatencyMs} ms` : p.probeLatencyMs != null ? `${p.probeLatencyMs} ms` : "—"}</span>
                      {p.calls > 0 && <span className="text-ink-3">· {t("{calls} appel(s), {failures} échec(s)", { calls: p.calls, failures: p.failures })}</span>}
                    </li>
                  ))}
                </ul>
              </div>
            )}
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Contexte local automatique (RAG)")}</div>
                <div className="text-xs text-ink-2">{t("Recherche dans le workspace, la bibliothèque, la mémoire et les conversations pour enrichir chaque demande (outil local_search inclus).")}</div>
              </div>
              <Switch label={t("Contexte local automatique (RAG)")} checked={draft.ragAutoContext ?? true} onChange={(v) => setDraft({ ...draft, ragAutoContext: v })} />
            </div>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Reprise automatique des exécutions interrompues")}</div>
                <div className="text-xs text-ink-2">{t("Au démarrage, reprend depuis le dernier checkpoint les runs laissés en cours par un arrêt brutal (max 2 reprises en chaîne).")}</div>
              </div>
              <Switch label={t("Reprise automatique des exécutions interrompues")} checked={draft.autoResumeInterrupted ?? true} onChange={(v) => setDraft({ ...draft, autoResumeInterrupted: v })} />
            </div>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Index vectoriel automatique")}</div>
                <div className="text-xs text-ink-2">{t("Met à jour l'index sémantique du workspace et de la bibliothèque toutes les 10 minutes avec le modèle d'embeddings Ollama configuré.")}</div>
              </div>
              <Switch label={t("Index vectoriel automatique")} checked={draft.ragAutoIndex ?? true} onChange={(v) => setDraft({ ...draft, ragAutoIndex: v })} />
            </div>
            {ragStatus && (
              <div className="rounded-[12px] border border-line/70 bg-surface/50 p-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="text-xs font-medium text-ink-2">{t("Index vectoriel local (RAG)")}</div>
                  <Button size="sm" variant="secondary" icon={<RefreshCw className="size-3.5" />} loading={busyRag} onClick={() => void indexRag()}>{t("Indexer maintenant")}</Button>
                </div>
                <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-ink-2">
                  <span>{t("{count} vecteur(s)", { count: ragStatus.total })}</span>
                  <span>· {t("workspace :")} {ragStatus.workspace}</span>
                  <span>· {t("bibliothèque :")} {ragStatus.library}</span>
                  <span>· {t("modèle :")} <span className="font-mono text-ink">{ragStatus.embeddingModel}</span></span>
                  {ragStatus.lastIndexedAt > 0 && <span>· {t("dernier index :")} {new Date(ragStatus.lastIndexedAt).toLocaleString()}</span>}
                </div>
              </div>
            )}
            {usage && (usage.byModel?.length ?? 0) > 0 && (
              <div className="rounded-[12px] border border-line/70 bg-surface/50 p-3">
                <div className="text-xs font-medium text-ink-2">{t("Benchmark local des modèles (30 derniers jours)")}</div>
                <div className="mt-2 overflow-x-auto">
                  <table className="w-full text-left text-xs">
                    <thead className="text-ink-3">
                      <tr><th className="pb-1 font-medium">{t("Modèle")}</th><th className="pb-1 text-right font-medium">{t("Exécutions")}</th><th className="pb-1 text-right font-medium">{t("Tokens")}</th><th className="pb-1 text-right font-medium">{t("Coût (USD)")}</th></tr>
                    </thead>
                    <tbody>
                      {[...(usage.byModel ?? [])].sort((a, b) => (b.totalTokens ?? 0) - (a.totalTokens ?? 0)).slice(0, 8).map((m) => (
                        <tr key={m.model ?? "?"} className="border-t border-line/50">
                          <td className="py-1 pr-2 font-mono text-[11px] text-ink">{m.model || "—"}</td>
                          <td className="py-1 text-right font-mono text-ink-2">{m.count ?? 0}</td>
                          <td className="py-1 text-right font-mono text-ink-2">{m.totalTokens ?? 0}</td>
                          <td className="py-1 text-right font-mono text-ink-2">{Number(m.costUsd ?? 0).toFixed(4)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            )}
            <Field label={t("Domaines bloqués (séparés par des virgules)")} htmlFor="set-blocked">
              <TextInput id="set-blocked" value={draft.blockedDomains} onChange={(e) => setDraft({ ...draft, blockedDomains: e.target.value })} placeholder="exemple.com, banque.fr" />
            </Field>
            <Field label={t("Domaines autorisés (liste blanche, séparés par des virgules)")} htmlFor="set-egress-allowed" hint={t("Liste blanche optionnelle du proxy egress : vide = tous les domaines (hors domaines bloqués).")}>
              <TextInput id="set-egress-allowed" value={draft.egressAllowedDomains ?? ""} onChange={(e) => setDraft({ ...draft, egressAllowedDomains: e.target.value })} placeholder="api.openai.com, github.com" />
            </Field>
            <Field label={t("Méthodes HTTP bloquées (ex. DELETE, PUT)")} htmlFor="set-egress-methods" hint={t("Méthodes refusées par le proxy egress (TRACE et TRACK sont toujours bloquées).")}>
              <TextInput id="set-egress-methods" value={draft.egressBlockedMethods ?? ""} onChange={(e) => setDraft({ ...draft, egressBlockedMethods: e.target.value })} placeholder="DELETE, PUT" />
            </Field>
            <Field label={t("Règles méthode par domaine (domaine=GET,POST, une par ligne)")} htmlFor="set-egress-domain-methods" hint={t("Ex. api.exemple.com=GET,POST autorise uniquement ces méthodes sur ce domaine et ses sous-domaines.")}>
              <textarea id="set-egress-domain-methods" value={draft.egressDomainMethods ?? ""} onChange={(e) => setDraft({ ...draft, egressDomainMethods: e.target.value })} rows={2} placeholder="api.exemple.com=GET,POST" className="w-full rounded-[10px] border border-line-strong bg-surface px-3 py-2 font-mono text-xs text-ink focus:outline-none" />
            </Field>
            <Field label={t("Taille max des réponses egress (Mo)")} htmlFor="set-egress-max">
              <TextInput id="set-egress-max" type="number" min={1} max={1024} value={draft.egressMaxResponseMb ?? 64} onChange={(e) => setDraft({ ...draft, egressMaxResponseMb: Number(e.target.value) })} />
            </Field>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Bloquer les téléchargements exécutables (proxy egress)")}</div>
                <div className="text-xs text-ink-2">{t("Refuse les réponses .exe, .msi, .bat, .sh, .AppImage, .jar, .apk… au niveau du proxy L7.")}</div>
              </div>
              <Switch label={t("Bloquer les téléchargements exécutables (proxy egress)")} checked={draft.egressBlockExecutables ?? true} onChange={(v) => setDraft({ ...draft, egressBlockExecutables: v })} />
            </div>
            <Field label={t("Budgets par portée (project:Nom=jetons,USD · employee:ID=… · workflow:ID=…)")} htmlFor="set-budget-rules" hint={t("Une règle par ligne ; le budget s'applique en plus du budget de session. 0 = illimité.")}>
              <textarea id="set-budget-rules" value={draft.budgetRules ?? ""} onChange={(e) => setDraft({ ...draft, budgetRules: e.target.value })} rows={2} placeholder="project:Alpha=100000,5" className="w-full rounded-[10px] border border-line-strong bg-surface px-3 py-2 font-mono text-xs text-ink focus:outline-none" />
            </Field>
            <Field label={t("Motifs d'injection personnalisés (séparés par des virgules ou lignes)")} htmlFor="set-inj-patterns">
              <textarea id="set-inj-patterns" value={draft.injectionExtraPatterns ?? ""} onChange={(e) => setDraft({ ...draft, injectionExtraPatterns: e.target.value })} rows={2} placeholder="mot interdit, autre motif" className="w-full rounded-[10px] border border-line-strong bg-surface px-3 py-2 font-mono text-xs text-ink focus:outline-none" />
            </Field>
            <Field label={t("Outils surveillés supplémentaires (noms séparés par des virgules)")} htmlFor="set-inj-tools">
              <TextInput id="set-inj-tools" value={draft.injectionWatchedTools ?? ""} onChange={(e) => setDraft({ ...draft, injectionWatchedTools: e.target.value })} placeholder="custom_outil, mon_mcp" />
            </Field>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Mode strict anti-injection")}</div>
                <div className="text-xs text-ink-2">{t("Signale aussi les contenus externes contenant des mots sensibles isolés (ignore, token, approval, mot de passe…).")}</div>
              </div>
              <Switch label={t("Mode strict anti-injection")} checked={draft.injectionStrict ?? false} onChange={(v) => setDraft({ ...draft, injectionStrict: v })} />
            </div>
            <Field label={t("Proxy egress local")} htmlFor="set-egress-url" hint={t("Toutes les requêtes sortantes de l'agent (navigateur, web_fetch, connecteurs, MCP distant, shell réseau) passent par ce proxy local avec règles de domaines/méthodes, DNS pinning et journal d'audit (Activité, type egress).")}>
              <TextInput id="set-egress-url" readOnly value={draft.egressProxyUrl || t("Inactif")} />
            </Field>
            <Field label={t("Effort de raisonnement par défaut")} htmlFor="set-effort" hint={t("Auto = paramètre du fournisseur ; Faible / Moyen / Élevé envoie l'effort au modèle (reasoning_effort, reasoning.effort ou think selon le fournisseur).")}>
              <select
                id="set-effort"
                value={draft.reasoningEffort ?? "auto"}
                onChange={(e) => setDraft({ ...draft, reasoningEffort: e.target.value })}
                className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
              >
                <option value="auto">{t("Auto")}</option>
                <option value="low">{t("Faible")}</option>
                <option value="medium">{t("Moyen")}</option>
                <option value="high">{t("Élevé")}</option>
              </select>
            </Field>
            <Field label={t("Nom de l'assistant")} htmlFor="set-assistant-name">
              <TextInput id="set-assistant-name" value={draft.assistantName} onChange={(e) => setDraft({ ...draft, assistantName: e.target.value })} placeholder="Wroom" maxLength={60} />
            </Field>
            <Field label={t("Personnalité / style de l'assistant (optionnel)")} htmlFor="set-assistant-personality">
              <TextInput id="set-assistant-personality" value={draft.assistantPersonality} onChange={(e) => setDraft({ ...draft, assistantPersonality: e.target.value })} placeholder={t("Ex. direct, chaleureux, vouvoiement, réponses courtes…")} maxLength={1500} />
            </Field>
            <Field label={t("Ma position (ville / quartier pour les recherches locales)")} htmlFor="set-user-location" hint={t("Utilisée pour « j'ai faim », « près de moi », etc. Vide = détection automatique approximative par IP au premier besoin.")}>
              <TextInput id="set-user-location" value={draft.userLocation ?? ""} onChange={(e) => setDraft({ ...draft, userLocation: e.target.value })} placeholder={t("Ex. Rabat, Maroc")} maxLength={200} />
            </Field>
            <Field label={t("Préférences personnelles (mémoire)")} htmlFor="set-user-preferences" hint={t("Aliments, budget, style, habitudes… utilisés dans les réponses et recherches locales. Wroom y ajoute aussi automatiquement vos préférences exprimées en discussion.")}>
              <textarea id="set-user-preferences" value={draft.userPreferences ?? ""} onChange={(e) => setDraft({ ...draft, userPreferences: e.target.value })} rows={3} placeholder={t("Ex. j'aime les restos calmes, budget 150 MAD, pas d'épicé…")} maxLength={2000} className="w-full rounded-[10px] border border-line-strong bg-surface px-3 py-2 text-sm text-ink focus:outline-none" />
            </Field>
            <Field label={t("Intérêts et contexte personnel (mémoire)")} htmlFor="set-user-interests" hint={t("Vos centres d'intérêt, projets, habitudes et informations utiles que Wroom doit garder en tête.")}>
              <textarea id="set-user-interests" value={draft.userInterests ?? ""} onChange={(e) => setDraft({ ...draft, userInterests: e.target.value })} rows={3} placeholder={t("Ex. passionné de cuisine marocaine, projets web, aime les endroits calmes…")} maxLength={1500} className="w-full rounded-[10px] border border-line-strong bg-surface px-3 py-2 text-sm text-ink focus:outline-none" />
            </Field>
            <div className="rounded-[12px] border border-line/70 bg-surface/50 p-3">
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="min-w-0 flex-1">
                  <div className="text-sm font-medium text-ink">{t("Profil mémoire (Identité, Âme, Mémoire, Intérêts)")}</div>
                  <p className="mt-1 text-xs text-ink-2">{t("Exportez ces quatre volets en archive ZIP ou en texte Markdown, ou importez un fichier ZIP / Markdown / texte (IDENTITY.md, SOUL.md, MEMORY.md, INTERESTS.md). Les champs ci-dessus sont mis à jour automatiquement.")}</p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  <Button size="sm" variant="secondary" icon={<Download className="size-3.5" />} loading={profileBusy === "export-zip"} disabled={!!profileBusy} onClick={() => void exportProfile("zip")}>{t("Exporter (ZIP)")}</Button>
                  <Button size="sm" variant="ghost" icon={<Download className="size-3.5" />} loading={profileBusy === "export-text"} disabled={!!profileBusy} onClick={() => void exportProfile("text")}>{t("Exporter (.md)")}</Button>
                  <label className="inline-flex cursor-pointer items-center gap-1.5 rounded-full border border-line px-3 py-1.5 text-sm text-ink-2 hover:text-ink">
                    <Upload className="size-3.5" aria-hidden />
                    {t("Importer un profil")}
                    <input
                      type="file"
                      accept=".zip,.md,.markdown,.txt,.json,application/zip,text/markdown,text/plain,application/json"
                      className="sr-only"
                      disabled={!!profileBusy}
                      onChange={(e) => {
                        const f = e.target.files?.[0];
                        e.target.value = "";
                        if (f) void importProfileFile(f);
                      }}
                    />
                  </label>
                </div>
              </div>
            </div>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Notifications push PWA (Web Push)")}</div>
                <div className="text-xs text-ink-2">{t("Envoyer les résultats des exécutions sur les appareils où la PWA a autorisé les notifications, même application fermée (HTTPS ou localhost requis).")}</div>
              </div>
              <Switch label={t("Notifications push PWA (Web Push)")} checked={draft.notifyPush} onChange={(v) => setDraft({ ...draft, notifyPush: v })} />
            </div>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Notifier via Telegram")}</div>
                <div className="text-xs text-ink-2">{t("Envoie le résultat aux connecteurs Telegram activés (premier chat autorisé).")}</div>
              </div>
              <Switch label={t("Notifier via Telegram")} checked={draft.notifyTelegram} onChange={(v) => setDraft({ ...draft, notifyTelegram: v })} />
            </div>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Notifier via WhatsApp")}</div>
                <div className="text-xs text-ink-2">{t("Envoie le résultat au destinataire par défaut des connecteurs WhatsApp activés.")}</div>
              </div>
              <Switch label={t("Notifier via WhatsApp")} checked={draft.notifyWhatsapp} onChange={(v) => setDraft({ ...draft, notifyWhatsapp: v })} />
            </div>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Réflexion mémoire automatique")}</div>
                <div className="text-xs text-ink-2">{t("Après chaque échange réussi, extrait les préférences et faits durables dans la mémoire long terme.")}</div>
              </div>
              <Switch label={t("Réflexion mémoire automatique")} checked={draft.memoryReflection} onChange={(v) => setDraft({ ...draft, memoryReflection: v })} />
            </div>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Garde-fou achats")}</div>
                <div className="text-xs text-ink-2">{t("Force l'approbation humaine pour toute action évoquant un achat, un paiement ou un abonnement, même si l'outil est autorisé.")}</div>
              </div>
              <Switch label={t("Garde-fou achats")} checked={draft.purchaseGuard} onChange={(v) => setDraft({ ...draft, purchaseGuard: v })} />
            </div>
            <div className="flex items-end gap-3">
              <div className="flex-1">
                <div className="text-sm font-medium text-ink">{t("Autoriser le réseau local / privé")}</div>
                <div className="text-xs text-ink-2">{t("Par défaut, les outils web et connecteurs refusent localhost et les adresses privées (anti-SSRF). Activez uniquement pour un service local de confiance.")}</div>
              </div>
              <Switch label={t("Autoriser le réseau local / privé")} checked={draft.allowPrivateNetwork} onChange={(v) => setDraft({ ...draft, allowPrivateNetwork: v })} />
            </div>
          </div>
          <div className="mt-4 rounded-[12px] bg-ink/5 p-3 text-sm text-ink-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="font-medium text-ink">{t("Webhook entrant")}</div>
              <div className="flex flex-wrap items-center gap-2">
                <Button size="sm" variant="ghost" icon={<Copy className="size-3.5" />} disabled={!webhookUrl} onClick={() => copyText(webhookUrl, t("URL copiée"))}>{t("Copier")}</Button>
                <Button size="sm" variant="ghost" icon={<RefreshCw className="size-3.5" />} loading={rotating} onClick={() => void rotateSecret()}>{t("Renouveler le secret")}</Button>
                <Button size="sm" variant="ghost" icon={<Save className="size-3.5" />} loading={backing} onClick={() => void backupDb()}>{t("Sauvegarder la base")}</Button>
              </div>
            </div>
            <p className="mt-1">{t("Activez l'API (Réglages › API & agent), puis POSTez {prompt} ou {workflow_id} sur cette URL.")}</p>
            <code className="mt-2 block break-all rounded bg-surface px-2 py-1.5 font-mono text-xs text-ink">{webhookUrl || "(API désactivée)"}</code>
            <p className="mt-1.5 text-xs text-ink-3">{t("Signature optionnelle : en-tête X-Wroom-Signature = HMAC-SHA256(secret, corps JSON brut) en hexadécimal.")}</p>
            <div className="mt-4 border-t border-line/60 pt-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="font-medium text-ink">{t("Tunnel public (WhatsApp/Meta, PWA à distance)")}</div>
                <div className="flex flex-wrap items-center gap-2">
                  <Button size="sm" variant="ghost" icon={<Globe className="size-3.5" />} loading={busyTunnel} disabled={!!tunnel?.running} onClick={() => void startTunnel()}>{t("Démarrer le tunnel")}</Button>
                  {tunnel?.running && <Button size="sm" variant="ghost" loading={busyTunnel} onClick={() => void stopTunnel()}>{t("Arrêter le tunnel")}</Button>}
                </div>
              </div>
              {tunnel?.running && tunnel.url ? (
                <>
                  <code className="mt-2 block break-all rounded bg-surface px-2 py-1.5 font-mono text-xs text-ink">{tunnel.url}</code>
                  <p className="mt-1 text-xs text-ink-3">{tunnel.note} {t("Ex. webhook WhatsApp :")} <code>{tunnel.url}/v1/connectors/whatsapp/webhook</code></p>
                </>
              ) : (
                <p className="mt-1 text-xs text-ink-3">
                  {tunnel?.hasCloudflared || tunnel?.hasTailscale
                    ? t("Crée une URL publique temporaire (Cloudflare quick tunnel) ou utilise l'IP Tailscale pour joindre l'API et la PWA depuis l'extérieur (activez l'API).")
                    : t("Installez cloudflared (pacman -S cloudflared) ou tailscale (pacman -S tailscale) pour exposer l'API/PWA à distance.")}
                </p>
              )}
            </div>
            <div className="mt-4 border-t border-line/60 pt-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="font-medium text-ink">{t("Interface mobile / PWA")}</div>
                <Button size="sm" variant="ghost" icon={<Copy className="size-3.5" />} disabled={!pwaUrl} onClick={() => copyText(pwaUrl, t("URL copiée"))}>{t("Copier")}</Button>
              </div>
              <p className="mt-1">{t("Ouvrez cette adresse sur votre téléphone (même réseau ou VPN) pour installer Wroom comme application web, discuter avec l'agent (clé API staff) et activer les notifications 🔔.")}</p>
              <code className="mt-2 block break-all rounded bg-surface px-2 py-1.5 font-mono text-xs text-ink">{pwaUrl || "(API désactivée)"}</code>
            </div>
          </div>
        </section>
      )}
    </div>
    <Confirm
      open={confirmRotate}
      title={t("Renouveler les clés SQLCipher ?")}
      body={t("agent.db et workspace.db seront re-chiffrés avec de nouvelles clés. Une clé de récupération exportée avant rotation devient obsolète : exportez-en une nouvelle ensuite.")}
      confirmLabel={t("Renouveler les clés")}
      danger
      busy={busyVault}
      onCancel={() => setConfirmRotate(false)}
      onConfirm={() => { setConfirmRotate(false); void rotateKeys(); }}
    />
    <Confirm
      open={!!restoreTarget}
      title={t("Restaurer cette sauvegarde ?")}
      body={t("Les fichiers de la sauvegarde seront préparés et appliqués au prochain redémarrage de Wroom (état, base agent et workspace actuels remplacés).")}
      confirmLabel={t("Restaurer")}
      danger
      busy={busyBackup === "restore"}
      onCancel={() => setRestoreTarget(null)}
      onConfirm={() => restoreTarget && void restoreBackup(restoreTarget)}
    />
    </>
  );
}

export function Connectors({ initialTab }: { initialTab?: string }) {
  const validTab = (value?: string): Tab => value === "mcp" || value === "tools" || value === "vault" || value === "runtime" ? value : "connectors";
  const [tab, setTab] = useState<Tab>(() => validTab(initialTab));
  useEffect(() => {
    setTab(validTab(initialTab));
  }, [initialTab]);
  const [loading, setLoading] = useState(true);
  const [kinds, setKinds] = useState<ConnectorKind[]>([]);
  const [connectors, setConnectors] = useState<Connector[]>([]);
  const [connDialog, setConnDialog] = useState<ConnectorForm | null>(null);
  const [mcpServers, setMcpServers] = useState<McpServer[]>([]);
  const [mcpDialog, setMcpDialog] = useState<McpForm | null>(null);
  const [tools, setTools] = useState<AgentTool[]>([]);
  const [skills, setSkills] = useState<SkillTool[]>([]);
  const [memories, setMemories] = useState<{ id: number; text: string; tags: string; ts: number; embedded?: boolean }[]>([]);
  const [memoryQuery, setMemoryQuery] = useState("");
  const [memoryResults, setMemoryResults] = useState<{ items: { id: number; text: string; tags: string; score: number }[]; embedded: boolean } | null>(null);
  const [memorySearching, setMemorySearching] = useState(false);
  const searchMemories = async () => {
    if (!memoryQuery.trim()) return;
    setMemorySearching(true);
    try {
      const r = await call<{ items: { id: number; text: string; tags: string; score: number }[]; embedded: boolean }>("memory.search", { query: memoryQuery.trim(), limit: 20 });
      setMemoryResults(r);
    } catch {
      /* toast */
    } finally {
      setMemorySearching(false);
    }
  };
  const [skillDialog, setSkillDialog] = useState(false);
  const [skillDetail, setSkillDetail] = useState<SkillTool | null>(null);
  const [memoryDialog, setMemoryDialog] = useState<{ id?: number; text: string; tags: string } | null>(null);
  const [settings, setSettings] = useState<AgentSettings | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<{ type: "connector" | "mcp" | "skill" | "memory"; id: string; label: string } | null>(null);
  const [filter, setFilter] = useState("");

  const refresh = useCallback(async () => {
    const [k, c, ms, tl, sk, st, mem] = await Promise.allSettled([
      call<{ items: ConnectorKind[] }>("connector.kinds", {}, { quiet: true }),
      call<{ items: Connector[] }>("connector.list", {}, { quiet: true }),
      call<{ items: McpServer[] }>("mcpServer.list", {}, { quiet: true }),
      call<{ items: AgentTool[] }>("agent.tools", {}, { quiet: true }),
      call<{ items: SkillTool[] }>("skill.list", {}, { quiet: true }),
      call<AgentSettings>("agent.settings", {}, { quiet: true }),
      call<{ items: { id: number; text: string; tags: string; ts: number; embedded?: boolean }[] }>("memory.list", {}, { quiet: true }),
    ]);
    if (k.status === "fulfilled") setKinds(k.value.items ?? []);
    if (c.status === "fulfilled") setConnectors(c.value.items ?? []);
    if (ms.status === "fulfilled") setMcpServers(ms.value.items ?? []);
    if (tl.status === "fulfilled") setTools(tl.value.items ?? []);
    if (sk.status === "fulfilled") setSkills(sk.value.items ?? []);
    if (st.status === "fulfilled") setSettings(st.value);
    if (mem.status === "fulfilled") setMemories(mem.value.items ?? []);
    setLoading(false);
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | null = null;
    const off = onEntity((type) => {
      if (type !== "skill") return;
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => void refresh(), 250);
    });
    return () => {
      off();
      if (timer) clearTimeout(timer);
    };
  }, [refresh]);

  const toggleSkill = async (skill: SkillTool, enabled: boolean) => {
    setSkills((cur) => cur.map((x) => x.id === skill.id ? { ...x, enabled } : x));
    await call("skill.toggle", { id: skill.id, enabled }, { quiet: true }).catch(() => undefined);
    void refresh();
  };

  const setAutoLearn = async (enabled: boolean) => {
    setSettings((cur) => (cur ? { ...cur, autoLearnSkills: enabled } : cur));
    await call("agent.settingsSet", { key: "autoLearnSkills", value: enabled }, { quiet: true }).catch(() => undefined);
    pushToast({ tone: "ok", title: enabled ? t("Apprentissage automatique activé") : t("Apprentissage automatique désactivé") }, 2500);
  };

  const filteredTools = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return tools;
    return tools.filter((x) => x.name.toLowerCase().includes(q) || x.description.toLowerCase().includes(q));
  }, [tools, filter]);

  const toggleConnector = async (c: Connector) => {
    await call("connector.save", { id: c.id, kind: c.kind, label: c.label, config: c.config, enabled: !c.enabled }, { quiet: true }).catch(() => undefined);
    void refresh();
  };

  const testConnector = async (c: Connector) => {
    try {
      const r = await call<{ ok?: boolean; message?: string }>("connector.test", { id: c.id });
      pushToast({ tone: "ok", title: t("Test réussi"), body: r.message }, 4000);
    } catch {
      // toast
    }
    void refresh();
  };

  const editConnector = (c: Connector) => {
    const schema = kinds.find((k) => k.kind === c.kind);
    const fields: Record<string, string> = {};
    for (const f of schema?.fields ?? []) {
      const v = c.config?.[f.name];
      fields[f.name] = f.type === "boolean" ? String(v !== false) : v == null ? "" : String(v);
    }
    setConnDialog({ id: c.id, kind: c.kind, label: c.label, enabled: c.enabled, fields });
  };

  const newConnector = () => {
    const first = kinds[0];
    if (!first) {
      pushToast({ tone: "danger", title: t("Types de connecteurs indisponibles"), body: t("Rechargez la page ou vérifiez la version de Wroom.") }, 5000);
      void refresh();
      return;
    }
    const fields: Record<string, string> = {};
    for (const f of first.fields) fields[f.name] = f.type === "boolean" ? "true" : "";
    setConnDialog({ kind: first.kind, label: "", enabled: true, fields });
  };

  const editMcp = (s: McpServer) => setMcpDialog({
    id: s.id, label: s.label, transport: s.transport, url: s.url ?? "", command: s.command ?? "",
    args: Array.isArray(s.args) && s.args.length ? JSON.stringify(s.args) : "",
    env: s.env && Object.keys(s.env).length ? JSON.stringify(s.env) : "",
    headers: "", enabled: s.enabled,
  });

  const remove = async () => {
    if (!deleteTarget) return;
    if (deleteTarget.type === "connector") await call("connector.remove", { id: deleteTarget.id }, { quiet: true }).catch(() => undefined);
    if (deleteTarget.type === "mcp") await call("mcpServer.remove", { id: deleteTarget.id }, { quiet: true }).catch(() => undefined);
    if (deleteTarget.type === "skill") await call("skill.delete", { id: deleteTarget.id }, { quiet: true }).catch(() => undefined);
    if (deleteTarget.type === "memory") await call("memory.delete", { id: Number(deleteTarget.id) }, { quiet: true }).catch(() => undefined);
    setDeleteTarget(null);
    void refresh();
  };

  return (
    <div className="flex h-full min-h-0 flex-col px-8 pt-6">
      <SectionTitle
        actions={
          <>
            <Button size="sm" variant="secondary" icon={<Brain className="size-4" />} onClick={() => navigate("/settings/memory")}>{t("Mémoire")}</Button>
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} onClick={() => void refresh()}>{t("Actualiser")}</Button>
          </>
        }
      >
        {t("Connecteurs & outils")}
      </SectionTitle>
      <p className="mt-1 text-sm text-ink-2">{t("Branchez vos applications, serveurs MCP, outils personnalisés, navigateur piloté et voix locale. Secrets conservés dans le coffre de connexions chiffré (trousseau système).")}</p>

      <div className="mt-4 flex flex-wrap items-center gap-3">
        <Segmented<Tab>
          label={t("Sections")}
          value={tab}
          onChange={setTab}
          options={[
            { value: "connectors", label: t("Connecteurs") },
            { value: "mcp", label: t("Serveurs MCP") },
            { value: "tools", label: t("Outils & skills") },
            { value: "vault", label: t("Coffre") },
            { value: "runtime", label: t("Navigateur, voix & agent") },
          ]}
        />
      </div>

      <div className="scroll-area mt-4 min-h-0 flex-1 overflow-y-auto pb-5">
        {loading ? (
          <div className="flex justify-center py-12"><Spinner label={t("Chargement…")} /></div>
        ) : tab === "connectors" ? (
          <div className="flex flex-col gap-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="min-w-0 flex-1 text-sm text-ink-2">{t("E-mail, calendrier, Telegram, GitHub, Notion, RSS, webhooks, WhatsApp, Instagram, Meta Ads, HubSpot, Xero…")}</p>
              <Button size="sm" icon={<Plus className="size-4" />} onClick={newConnector}>{t("Nouveau connecteur")}</Button>
            </div>
            {connectors.length === 0 ? (
              <div className="glass-card rounded-lg px-6 py-10 text-center text-sm text-ink-2">{t("Aucun connecteur configuré. Ajoutez-en un pour donner de nouvelles capacités à l'agent.")}</div>
            ) : connectors.map((c) => (
              <article key={c.id} className="glass-card flex flex-wrap items-center gap-4 rounded-lg p-4">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <h2 className="text-md font-semibold text-ink">{c.label}</h2>
                    <Pill tone="neutral">{kinds.find((k) => k.kind === c.kind)?.label ?? c.kind}</Pill>
                    <Pill tone={c.lastError ? "danger" : c.lastCheck ? "ok" : "neutral"}>{c.lastError ? t("Erreur") : c.lastCheck ? t("Testé") : t("Non testé")}</Pill>
                  </div>
                  {c.lastError && <p className="mt-1 text-sm text-danger-ink">{c.lastError}</p>}
                  <p className="mt-1 text-xs text-ink-3">
                    {c.secretsLocked ? <Pill tone="attention">{t("Coffre verrouillé")}</Pill> : null}{" "}
                    {t("Secrets définis :")} {c.secretsSet && c.secretsSet.length > 0 ? c.secretsSet.join(", ") : "—"}
                  </p>
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  <Switch label={t("Activé")} checked={c.enabled} onChange={() => void toggleConnector(c)} />
                  <Button size="sm" variant="secondary" onClick={() => void testConnector(c)}>{t("Tester")}</Button>
                  <IconButton label={t("Modifier")} size="sm" onClick={() => editConnector(c)}><Pencil className="size-4" /></IconButton>
                  <IconButton label={t("Supprimer")} size="sm" onClick={() => setDeleteTarget({ type: "connector", id: c.id, label: c.label })}><Trash2 className="size-4" /></IconButton>
                </div>
              </article>
            ))}
          </div>
        ) : tab === "mcp" ? (
          <div className="flex flex-col gap-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="min-w-0 flex-1 text-sm text-ink-2">{t("Connectez des serveurs MCP externes (HTTP JSON-RPC ou stdio). Leurs outils sont préfixés mcp__ et soumis à approbation par défaut.")}</p>
              <Button size="sm" icon={<Plus className="size-4" />} onClick={() => setMcpDialog(EMPTY_MCP)}>{t("Nouveau serveur MCP")}</Button>
            </div>
            {mcpServers.length === 0 ? (
              <div className="glass-card rounded-lg px-6 py-10 text-center text-sm text-ink-2">{t("Aucun serveur MCP. Exemple : http://127.0.0.1:47821/mcp avec une clé API Wroom de portée staff.")}</div>
            ) : mcpServers.map((s) => (
              <article key={s.id} className="glass-card flex flex-wrap items-center gap-4 rounded-lg p-4">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <h2 className="text-md font-semibold text-ink">{s.label}</h2>
                    <Pill tone="neutral">{s.transport}</Pill>
                    <Pill tone={s.status === "ready" ? "ok" : s.status === "error" ? "danger" : "neutral"}>{s.status === "ready" ? t("Prêt") : s.status === "error" ? t("Erreur") : t("Inconnu")}</Pill>
                    <Pill tone="neutral">{`${s.toolCount ?? 0} ${t("outils")}`}</Pill>
                  </div>
                  <p className="mt-1 break-all font-mono text-xs text-ink-3">{s.transport === "http" ? s.url : `${s.command ?? ""} ${Array.isArray(s.args) ? s.args.join(" ") : ""}`}</p>
                  {s.lastError && <p className="mt-1 text-sm text-danger-ink">{s.lastError}</p>}
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  <Switch label={t("Activé")} checked={s.enabled} onChange={(v) => void call("mcpServer.toggle", { id: s.id, enabled: v }, { quiet: true }).catch(() => undefined).then(() => refresh())} />
                  <Button size="sm" variant="secondary" onClick={() => void call("mcpServer.refresh", { id: s.id }).catch(() => undefined).then(() => refresh())}>{t("Rafraîchir")}</Button>
                  <IconButton label={t("Modifier")} size="sm" onClick={() => editMcp(s)}><Pencil className="size-4" /></IconButton>
                  <IconButton label={t("Supprimer")} size="sm" onClick={() => setDeleteTarget({ type: "mcp", id: s.id, label: s.label })}><Trash2 className="size-4" /></IconButton>
                </div>
              </article>
            ))}
          </div>
        ) : tab === "tools" ? (
          <div className="flex flex-col gap-4">
            <section className="glass-card rounded-lg p-5">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <h2 className="text-md font-semibold text-ink">{t("Outils & politiques d'approbation")}</h2>
                  <p className="mt-1 text-sm text-ink-2">{t("Autoriser = exécuté directement ; Demander = validation dans la fenêtre Wroom ; Refuser = bloqué. Toute action est journalisée.")}</p>
                </div>
                <TextInput value={filter} onChange={(e) => setFilter(e.target.value)} placeholder={t("Filtrer les outils…")} className="h-9 w-56" />
              </div>
              <div className="mt-4 flex flex-col divide-y divide-line/60">
                {filteredTools.map((tool) => (
                  <div key={tool.name} className="flex flex-wrap items-center gap-3 py-2.5">
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2 font-mono text-xs font-medium text-ink"><Terminal className="size-3.5 shrink-0 text-ink-3" aria-hidden />{tool.name}</div>
                      <p className="mt-0.5 line-clamp-2 text-xs text-ink-2">{tool.description}</p>
                    </div>
                    <select
                      aria-label={`${t("Politique pour")} ${tool.name}`}
                      value={tool.policy ?? "ask"}
                      onChange={(e) => void call("agent.policySet", { tool: tool.name, policy: e.target.value }, { quiet: true }).catch(() => undefined).then(() => refresh())}
                      className="h-8 shrink-0 rounded-full border border-line-strong bg-surface px-2.5 text-xs text-ink"
                    >
                      <option value="allow">{t("Autoriser")}</option>
                      <option value="ask">{t("Demander")}</option>
                      <option value="deny">{t("Refuser")}</option>
                    </select>
                  </div>
                ))}
                {filteredTools.length === 0 && <p className="py-4 text-sm text-ink-3">{t("Aucun outil ne correspond au filtre.")}</p>}
              </div>
            </section>

            <section className="glass-card rounded-lg p-5">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <h2 className="text-md font-semibold text-ink">{t("Compétences & outils personnalisés")}</h2>
                  <p className="mt-1 text-sm text-ink-2">{t("Scripts bash/python et procédures apprises par l'agent, exécutés dans la sandbox avec l'entrée dans SKILL_INPUT ou réinjectés comme méthode.")}</p>
                </div>
                <Button size="sm" icon={<Plus className="size-4" />} onClick={() => setSkillDialog(true)}>{t("Nouvel outil")}</Button>
              </div>
              <div className="mt-3 flex flex-wrap items-center justify-between gap-3 rounded-[12px] border border-line/70 bg-ink/[0.02] px-3 py-2.5">
                <div className="flex min-w-0 flex-1 items-start gap-2.5">
                  <Sparkles className="mt-0.5 size-4 shrink-0 text-accent-ink" aria-hidden />
                  <div className="min-w-0">
                    <div className="text-sm font-medium text-ink">{t("Apprentissage automatique des procédures")}</div>
                    <p className="text-xs text-ink-2">{t("Après une mission réussie avec au moins deux outils, Wroom en extrait une procédure réutilisable, classée et activable ci-dessous.")}</p>
                  </div>
                </div>
                <Switch label={t("Apprentissage automatique des procédures")} checked={settings?.autoLearnSkills ?? true} onChange={(v) => void setAutoLearn(v)} />
              </div>
              {skills.length === 0 ? (
                <p className="mt-3 text-sm text-ink-3">{t("Aucun outil personnalisé.")}</p>
              ) : (
                <div className="mt-3 flex flex-col divide-y divide-line/60">
                  {skills.map((s) => {
                    const used = s.usageCount ?? 0;
                    return (
                      <div key={s.id} data-testid={`skill-row-${s.id}`} className={`flex flex-wrap items-center gap-3 py-2.5 ${s.enabled === false ? "opacity-60" : ""}`}>
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span className="font-mono text-xs font-medium text-ink">skill_{s.name}</span>
                            <span className="rounded bg-ink/5 px-1.5 py-0.5 text-[10px] text-ink-3">{s.language}</span>
                            <Pill tone={s.source === "auto" ? "accent" : s.source === "learned" ? "ok" : "neutral"}>{t(SKILL_SOURCE_LABEL[s.source ?? "manual"] ?? "Manuel")}</Pill>
                            <span className="text-[10px] text-ink-3">{t("v{version}", { version: s.version ?? 1 })}</span>
                          </div>
                          <p className="text-xs text-ink-2">{s.description}</p>
                          <p className="mt-0.5 text-[11px] text-ink-3">{used > 0 ? t("Utilisée {used} fois · {rate}% de réussite", { used, rate: skillSuccessRate(s) }) : t("Jamais utilisée")}</p>
                        </div>
                        <Switch label={t("Compétence activée")} checked={s.enabled !== false} onChange={(v) => void toggleSkill(s, v)} />
                        <IconButton label={t("Voir")} size="sm" onClick={() => setSkillDetail(s)}><Eye className="size-4" /></IconButton>
                        <IconButton label={t("Supprimer")} size="sm" onClick={() => setDeleteTarget({ type: "skill", id: s.id, label: `skill_${s.name}` })}><Trash2 className="size-4" /></IconButton>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>

            <section className="glass-card rounded-lg p-5">
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div>
                  <h2 className="text-md font-semibold text-ink">{t("Mémoire long terme")}</h2>
                  <p className="mt-1 text-sm text-ink-2">{t("Souvenirs enregistrés par l'agent (memory_save), modifiables et retrouvés par recherche sémantique si le modèle d'embeddings Ollama est disponible, sinon par mots-clés.")}</p>
                </div>
                <div className="flex flex-wrap gap-2">
                  <Button size="sm" variant="secondary" icon={<Plus className="size-4" />} onClick={() => setMemoryDialog({ text: "", tags: "" })}>{t("Ajouter un souvenir")}</Button>
                  <Button size="sm" variant="ghost" onClick={async () => { const r = await call<{ path: string; count: number }>("memory.export").catch(() => null); if (r) pushToast({ tone: "ok", title: t("{count} souvenir(s) exporté(s)", { count: r.count }), body: r.path }, 6000); }}>{t("Exporter")}</Button>
                  <label className="inline-flex cursor-pointer items-center rounded-full border border-line px-3 py-1.5 text-sm text-ink-2 hover:text-ink">
                    {t("Importer")}
                    <input type="file" accept="application/json,.json" className="sr-only" onChange={async (e) => {
                      const f = e.target.files?.[0]; e.target.value = "";
                      if (!f) return;
                      try {
                        const parsed = JSON.parse(await f.text());
                        const items = Array.isArray(parsed) ? parsed : parsed.items ?? [];
                        const r = await call<{ imported: number; skipped: number }>("memory.import", { items });
                        pushToast({ tone: "ok", title: t("{imported} souvenir(s) importé(s), {skipped} ignoré(s)", { imported: r.imported, skipped: r.skipped }) }, 4000);
                        void refresh();
                      } catch { pushToast({ tone: "danger", title: t("Fichier JSON de souvenirs invalide.") }); }
                    }} />
                  </label>
                  <Button size="sm" variant="ghost" onClick={async () => { const r = await call<{ removed: number }>("memory.cleanup").catch(() => null); if (r) { pushToast({ tone: "ok", title: t("{count} doublon(s)/vide(s) nettoyé(s)", { count: r.removed }) }, 3500); void refresh(); } }}>{t("Nettoyer")}</Button>
                </div>
              </div>
              <div className="mt-3 flex flex-wrap items-center gap-2">
                <input value={memoryQuery} onChange={(e) => setMemoryQuery(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") void searchMemories(); }} placeholder={t("Recherche sémantique / mots-clés dans les souvenirs…")} aria-label={t("Rechercher dans les souvenirs")} className="h-9 min-w-[220px] flex-1 rounded-[10px] border border-line-strong bg-surface px-3 text-sm text-ink" />
                <Button size="sm" variant="secondary" loading={memorySearching} onClick={() => void searchMemories()}>{t("Rechercher")}</Button>
                {memoryResults && <Button size="sm" variant="ghost" onClick={() => { setMemoryResults(null); setMemoryQuery(""); }}>{t("Effacer")}</Button>}
              </div>
              {memoryResults && (
                <div className="mt-3 flex flex-col gap-2 rounded-[12px] border border-accent/40 bg-surface/60 p-3">
                  <div className="text-xs text-ink-3">{t("{count} résultat(s) · {mode}", { count: memoryResults.items.length, mode: memoryResults.embedded ? t("recherche vectorielle + mots-clés") : t("mots-clés (embeddings indisponibles)") })}</div>
                  {memoryResults.items.length === 0 && <p className="text-sm text-ink-3">{t("Aucun souvenir pertinent.")}</p>}
                  {memoryResults.items.map((m) => (
                    <div key={m.id} className="rounded-[8px] bg-surface px-3 py-2 text-sm">
                      <p className="text-ink">{m.text}</p>
                      <p className="mt-0.5 text-xs text-ink-3">{m.tags ? `${m.tags} · ` : ""}{t("pertinence {score}", { score: m.score })}</p>
                    </div>
                  ))}
                </div>
              )}
              {memories.length === 0 ? (
                <p className="mt-3 text-sm text-ink-3">{t("Aucun souvenir enregistré.")}</p>
              ) : (
                <div className="mt-3 flex flex-col divide-y divide-line/60">
                  {memories.slice(0, 50).map((m) => (
                    <div key={m.id} className="flex items-start gap-3 py-2.5">
                      <div className="min-w-0 flex-1">
                        <p className="whitespace-pre-wrap text-sm text-ink">{m.text}</p>
                        <p className="mt-0.5 text-xs text-ink-3">{m.tags ? `${m.tags} · ` : ""}{m.embedded ? t("vectorisé") : t("mots-clés")}</p>
                      </div>
                      <IconButton label={t("Modifier")} size="sm" onClick={() => setMemoryDialog({ id: m.id, text: m.text, tags: m.tags })}><Pencil className="size-4" /></IconButton>
                      <IconButton label={t("Supprimer")} size="sm" onClick={() => setDeleteTarget({ type: "memory", id: String(m.id), label: m.text.slice(0, 80) })}><Trash2 className="size-4" /></IconButton>
                    </div>
                  ))}
                </div>
              )}
            </section>
          </div>
        ) : tab === "vault" ? (
          <ConnectionsVault onChanged={() => void refresh()} />
        ) : (
          <RuntimeTab settings={settings} onSettings={setSettings} />
        )}
      </div>

      {connDialog && <ConnectorDialog open kinds={kinds} initial={connDialog} onClose={() => setConnDialog(null)} onSaved={() => void refresh()} />}
      {mcpDialog && <McpDialog open initial={mcpDialog} onClose={() => setMcpDialog(null)} onSaved={() => void refresh()} />}
      <SkillDialog open={skillDialog} onClose={() => setSkillDialog(false)} onSaved={() => void refresh()} />
      <SkillDetailDialog skill={skillDetail} onClose={() => setSkillDetail(null)} />
      {memoryDialog && <MemoryDialog open initial={memoryDialog} onClose={() => setMemoryDialog(null)} onSaved={() => void refresh()} />}
      <Confirm
        open={!!deleteTarget}
        title={t("Supprimer cet élément ?")}
        body={deleteTarget?.label}
        confirmLabel={t("Supprimer")}
        danger
        onCancel={() => setDeleteTarget(null)}
        onConfirm={() => void remove()}
      />
    </div>
  );
}
