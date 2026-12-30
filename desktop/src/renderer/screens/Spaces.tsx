import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Clock, Code, Eye, History, LayoutDashboard, Pencil, Plus, RefreshCw, Save, Share2, Trash2 } from "lucide-react";
import type { Space, SpaceSummary } from "@shared/agent";
import { t } from "@shared/i18n";
import { call } from "../lib/api";
import { onEntity, pushToast, useUi } from "../lib/store";
import { Confirm, Dialog } from "../components/Overlay";
import { Button, Field, IconButton, Pill, SectionTitle, Spinner, TextInput } from "../components/ui";

const STARTER_HTML = `<!doctype html>
<html lang="fr"><head><meta charset="utf-8"><style>
*{box-sizing:border-box}body{margin:0;padding:24px;font-family:system-ui,-apple-system,Segoe UI,sans-serif;background:#f6f7fb;color:#141a2e}
.card{max-width:720px;margin:0 auto;background:#fff;border:1px solid #e3e6ef;border-radius:16px;padding:20px}
h1{margin:0 0 6px;font-size:22px}p{margin:0 0 16px;color:#5b647c}
.row{display:flex;gap:8px}input,select,textarea{font:inherit;padding:10px 12px;border:1px solid #d6dae6;border-radius:10px;flex:1}
button{font:inherit;border:0;border-radius:10px;padding:10px 14px;background:#2563eb;color:#fff;font-weight:600;cursor:pointer}
ul{list-style:none;padding:0;margin:16px 0 0;display:flex;flex-direction:column;gap:8px}
li{display:flex;justify-content:space-between;align-items:center;gap:8px;padding:10px 12px;border:1px solid #e3e6ef;border-radius:10px;background:#fbfcff}
li.done span{text-decoration:line-through;color:#8a93aa}.del{background:transparent;color:#b91c1c;padding:4px 8px}
.stats{display:flex;gap:12px;margin-top:14px;font-size:13px;color:#5b647c}
</style></head><body><div class="card">
<h1>Suivi de tâches</h1><p>Ajoutez une tâche, cochez-la : l'état est conservé automatiquement dans Wroom.</p>
<div class="row"><input id="new" placeholder="Nouvelle tâche…"><button id="add">Ajouter</button></div>
<ul id="list"></ul><div class="stats" id="stats"></div>
</div><script>
let items = (window.wroomSpace.state.items || []);
function save(){ window.wroomSpace.save({ items }); render(); }
function render(){
  const ul=document.getElementById('list'); ul.innerHTML='';
  items.forEach((it,idx)=>{ const li=document.createElement('li'); if(it.done) li.className='done';
    const label=document.createElement('span'); label.textContent=it.text;
    const box=document.createElement('input'); box.type='checkbox'; box.style.flex='0'; box.checked=!!it.done;
    box.onchange=()=>{ items[idx].done=box.checked; save(); };
    const del=document.createElement('button'); del.className='del'; del.textContent='✕'; del.onclick=()=>{ items.splice(idx,1); save(); };
    const left=document.createElement('div'); left.style.cssText='display:flex;align-items:center;gap:10px;flex:1'; left.append(box,label);
    li.append(left,del); ul.append(li);
  });
  const done=items.filter(i=>i.done).length;
  document.getElementById('stats').textContent = items.length + ' tâche(s) · ' + done + ' terminée(s)';
}
document.getElementById('add').onclick=()=>{ const el=document.getElementById('new'); const v=el.value.trim(); if(!v) return; items.push({text:v,done:false}); el.value=''; save(); };
document.getElementById('new').addEventListener('keydown',(e)=>{ if(e.key==='Enter') document.getElementById('add').click(); });
render();
</script></body></html>`;

function buildDoc(html: string, state: Record<string, unknown>): string {
  const safeState = JSON.stringify(state ?? {}).replace(/</g, "\\u003c");
  const bridge = `<script>(function(){window.wroomSpace={state:${safeState},save:function(s){this.state=s;try{parent.postMessage({type:'wroom-space-save',state:s},'*')}catch(e){}}};window.addEventListener('message',function(e){if(e.data&&e.data.type==='wroom-space-state'){window.wroomSpace.state=e.data.state;if(typeof window.wroomSpace.onState==='function')window.wroomSpace.onState(e.data.state);}});})();</script>`;
  // The bridge must exist before the space's own scripts run (default tracker script reads window.wroomSpace).
  if (/<\/head>/i.test(html)) return html.replace(/<\/head>/i, `${bridge}</head>`);
  if (/<body[^>]*>/i.test(html)) return html.replace(/<body[^>]*>/i, (m) => `${m}${bridge}`);
  if (/<html[^>]*>/i.test(html)) return html.replace(/<html[^>]*>/i, (m) => `${m}${bridge}`);
  return `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">${bridge}<style>html,body{margin:0;font-family:system-ui,-apple-system,Segoe UI,sans-serif}</style></head><body>${html}</body></html>`;
}

interface SpaceForm {
  id?: string;
  title: string;
  description: string;
  icon: string;
  html: string;
}

const EMPTY_FORM: SpaceForm = { title: "", description: "", icon: "📊", html: STARTER_HTML };

function SpaceDialog({ open, initial, onClose, onSaved }: { open: boolean; initial: SpaceForm; onClose: () => void; onSaved: (id: string) => void }) {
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
    if (!form.title.trim()) {
      setError(t("Le titre est requis."));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const r = await call<{ space: Space }>("space.save", {
        id: form.id,
        title: form.title.trim(),
        description: form.description.trim(),
        icon: form.icon.trim() || "📊",
        html: form.html,
      });
      pushToast({ tone: "ok", title: t("Espace enregistré") }, 2500);
      onSaved(r.space.id);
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
      title={form.id ? t("Modifier l'espace") : t("Nouvel espace interactif")}
      width={760}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>{t("Annuler")}</Button>
          <Button icon={<Save className="size-4" />} loading={busy} onClick={() => void save()}>{t("Enregistrer")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <div className="grid grid-cols-[90px_1fr] gap-3">
          <Field label={t("Icône")} htmlFor="space-icon">
            <TextInput id="space-icon" value={form.icon} onChange={(e) => setForm({ ...form, icon: e.target.value })} placeholder="📊" maxLength={4} />
          </Field>
          <Field label={t("Titre")} htmlFor="space-title">
            <TextInput id="space-title" value={form.title} onChange={(e) => setForm({ ...form, title: e.target.value })} placeholder={t("Tableau de bord, tracker, guide…")} />
          </Field>
        </div>
        <Field label={t("Description (optionnelle)")} htmlFor="space-desc">
          <TextInput id="space-desc" value={form.description} onChange={(e) => setForm({ ...form, description: e.target.value })} />
        </Field>
        <Field label={t("HTML / CSS / JS (exécuté dans un cadre isolé ; état persistant via window.wroomSpace.save(objet))")} htmlFor="space-html">
          <textarea
            id="space-html"
            rows={16}
            value={form.html}
            onChange={(e) => setForm({ ...form, html: e.target.value })}
            spellCheck={false}
            className="w-full rounded-[12px] border border-line-strong bg-surface px-3 py-2 font-mono text-xs text-ink focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
          />
        </Field>
        {error && <p className="text-sm text-danger-ink" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}

export function Spaces({ initialId }: { initialId?: string }) {
  const [spaces, setSpaces] = useState<SpaceSummary[]>([]);
  const [selected, setSelected] = useState<string | null>(initialId ?? null);
  const [detail, setDetail] = useState<Space | null>(null);
  const [loading, setLoading] = useState(true);
  const [dialog, setDialog] = useState<SpaceForm | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<SpaceSummary | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [versions, setVersions] = useState<{ id: number; title: string; author: string; createdAt: number; bytes: number }[]>([]);
  const api = useUi((s) => s.snap?.api);
  const iframeRef = useRef<HTMLIFrameElement | null>(null);

  const refresh = useCallback(async () => {
    try {
      const r = await call<{ items: SpaceSummary[] }>("space.list", {}, { quiet: true });
      const items = r.items ?? [];
      setSpaces(items);
      setSelected((cur) => cur ?? items[0]?.id ?? null);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    if (initialId) setSelected(initialId);
  }, [initialId]);

  const loadDetail = useCallback(async (id: string | null) => {
    if (!id) {
      setDetail(null);
      return;
    }
    try {
      const r = await call<{ space: Space }>("space.get", { id }, { quiet: true });
      setDetail(r.space);
    } catch {
      setDetail(null);
    }
  }, []);

  useEffect(() => {
    void loadDetail(selected);
  }, [selected, loadDetail]);

  useEffect(
    () =>
      onEntity((type, payload) => {
        if (type !== "space.updated") return;
        const id = (payload as { id?: string })?.id;
        void refresh();
        if (!id || id === selected) void loadDetail(selected);
      }),
    [refresh, loadDetail, selected],
  );

  useEffect(() => {
    const handler = (event: MessageEvent) => {
      if (!detail || !iframeRef.current || event.source !== iframeRef.current.contentWindow) return;
      const data = event.data as { type?: string; state?: Record<string, unknown> } | null;
      if (data?.type === "wroom-space-save" && data.state && typeof data.state === "object") {
        setDetail((cur) => (cur ? { ...cur, state: data.state } : cur));
        void call("space.setState", { id: detail.id, state: data.state }, { quiet: true }).catch(() => undefined);
      }
    };
    window.addEventListener("message", handler);
    return () => window.removeEventListener("message", handler);
  }, [detail]);

  const edit = () => {
    if (!detail) return;
    setDialog({ id: detail.id, title: detail.title, description: detail.description, icon: detail.icon, html: detail.html });
  };

  const share = async (editable = false) => {
    if (!detail) return;
    setBusyAction(editable ? "share-edit" : "share");
    try {
      const r = await call<{ token: string; editToken?: string | null; path: string }>("space.share", { id: detail.id, editable });
      const port = api?.port ?? 47821;
      const host = api?.access === "lan" ? location.hostname : "127.0.0.1";
      const url = `http://${host}:${port}${r.path}${editable && r.editToken ? `?edit=${encodeURIComponent(r.editToken)}` : ""}`;
      try {
        await navigator.clipboard.writeText(url);
        pushToast({ tone: "ok", title: t("Lien de partage copié"), body: url }, 5000);
      } catch {
        pushToast({ tone: "info", title: t("Lien de partage"), body: url }, 7000);
      }
      await refresh();
      await loadDetail(detail.id);
    } catch {
      /* toast */
    } finally {
      setBusyAction(null);
    }
  };

  const unshare = async () => {
    if (!detail) return;
    setBusyAction("unshare");
    try {
      await call("space.unshare", { id: detail.id }, { quiet: true });
      pushToast({ tone: "ok", title: t("Partage révoqué") }, 2500);
      await refresh();
      await loadDetail(detail.id);
    } catch {
      /* toast */
    } finally {
      setBusyAction(null);
    }
  };

  const refreshNow = async () => {
    if (!detail) return;
    setBusyAction("refresh");
    try {
      await call("space.refreshNow", { id: detail.id });
      pushToast({ tone: "ok", title: t("L'agent met à jour l'espace…") }, 3500);
    } catch {
      /* toast */
    } finally {
      setBusyAction(null);
    }
  };

  const setRefresh = async (minutes: number) => {
    if (!detail) return;
    try {
      await call("space.setRefresh", { id: detail.id, minutes }, { quiet: true });
      await loadDetail(detail.id);
      await refresh();
    } catch {
      /* toast */
    }
  };

  const openHistory = async () => {
    if (!detail) return;
    try {
      const r = await call<{ items: { id: number; title: string; author: string; createdAt: number; bytes: number }[] }>("space.versions", { id: detail.id }, { quiet: true });
      setVersions(r.items ?? []);
      setHistoryOpen(true);
    } catch {
      /* toast */
    }
  };

  const restoreVersion = async (versionId: number) => {
    if (!detail) return;
    try {
      await call("space.restoreVersion", { id: detail.id, versionId }, { quiet: true });
      setHistoryOpen(false);
      pushToast({ tone: "ok", title: t("Version restaurée") }, 2500);
      await loadDetail(detail.id);
      await refresh();
    } catch {
      /* toast */
    }
  };

  const remove = async () => {
    if (!deleteTarget) return;
    await call("space.delete", { id: deleteTarget.id }, { quiet: true }).catch(() => undefined);
    setDeleteTarget(null);
    if (selected === deleteTarget.id) {
      setSelected(null);
      setDetail(null);
    }
    void refresh();
  };

  // Keep the iframe document stable when its state is saved (otherwise srcDoc changes and reloads the frame).
  const doc = useMemo(
    () => (detail ? buildDoc(detail.html, detail.state ?? {}) : ""),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [detail?.id, detail?.updatedAt, detail?.html],
  );

  return (
    <div className="flex h-full min-h-0 flex-col px-8 pt-6">
      <SectionTitle
        actions={
          <div className="flex items-center gap-2">
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} onClick={() => void refresh()}>{t("Actualiser")}</Button>
            <Button size="sm" icon={<Plus className="size-4" />} onClick={() => setDialog(EMPTY_FORM)}>{t("Nouvel espace")}</Button>
          </div>
        }
      >
        {t("Espaces interactifs")}
      </SectionTitle>
      <p className="mt-1 text-sm text-ink-2">{t("Tableaux de bord, trackers, guides et mini-outils créés par vous ou par l'agent. Le HTML s'exécute dans un cadre isolé et peut conserver son état localement.")}</p>

      {loading ? (
        <div className="flex justify-center py-12"><Spinner label={t("Chargement…")} /></div>
      ) : spaces.length === 0 ? (
        <div className="glass-card mt-5 flex flex-col items-center gap-3 rounded-lg px-6 py-12 text-center">
          <LayoutDashboard className="size-8 text-ink-3" aria-hidden />
          <div className="text-sm text-ink-2">{t("Aucun espace pour l'instant. Créez un tracker ou demandez à l'agent : « crée un tableau de bord de suivi de mes projets ».")}</div>
          <Button size="sm" icon={<Plus className="size-4" />} onClick={() => setDialog(EMPTY_FORM)}>{t("Créer un espace")}</Button>
        </div>
      ) : (
        <div className="mt-4 flex min-h-0 flex-1 gap-4 pb-5">
          <aside className="flex w-64 shrink-0 flex-col gap-2 overflow-y-auto pr-1">
            {spaces.map((s) => (
              <button
                key={s.id}
                type="button"
                onClick={() => setSelected(s.id)}
                className={`rounded-[14px] border px-3 py-2.5 text-left transition-colors ${selected === s.id ? "border-accent/40 bg-surface shadow-sm" : "border-line/60 bg-surface/50 hover:bg-surface"}`}
              >
                <div className="flex items-center gap-2">
                  <span className="text-lg" aria-hidden>{s.icon || "📊"}</span>
                  <span className="truncate text-sm font-medium text-ink">{s.title}</span>
                </div>
                {s.description && <p className="mt-1 line-clamp-2 text-xs text-ink-3">{s.description}</p>}
              </button>
            ))}
          </aside>
          <section className="glass-card flex min-w-0 flex-1 flex-col rounded-lg p-4">
            {detail ? (
              <>
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="text-xl" aria-hidden>{detail.icon}</span>
                      <h2 className="truncate text-md font-semibold text-ink">{detail.title}</h2>
                      <Pill tone="neutral"><Eye className="size-3.5" aria-hidden />{t("Aperçu isolé")}</Pill>
                      <Pill tone="ok"><Code className="size-3.5" aria-hidden />{t("HTML interactif")}</Pill>
                    </div>
                    {detail.description && <p className="mt-1 text-sm text-ink-2">{detail.description}</p>}
                    <div className="mt-1.5 flex flex-wrap items-center gap-2 text-xs text-ink-3">
                      <Clock className="size-3.5" aria-hidden />
                      <label className="inline-flex items-center gap-1.5">
                        <span>{t("Rafraîchissement auto")}</span>
                        <select
                          value={detail.refreshMinutes ?? 0}
                          onChange={(e) => void setRefresh(Number(e.target.value))}
                          aria-label={t("Rafraîchissement automatique")}
                          className="h-7 rounded-md border border-line-strong bg-surface px-1.5 text-xs text-ink"
                        >
                          <option value={0}>{t("Désactivé")}</option>
                          <option value={15}>{t("15 minutes")}</option>
                          <option value={60}>{t("1 heure")}</option>
                          <option value={360}>{t("6 heures")}</option>
                          <option value={1440}>{t("24 heures")}</option>
                        </select>
                      </label>
                      {detail.shareToken && <Pill tone={detail.editToken ? "attention" : "ok"}>{detail.editToken ? t("Partagé (édition)") : t("Partagé (lecture seule)")}</Pill>}
                      {detail.lastRefreshAt ? <span>{t("Dernière mise à jour par l'agent :")} {new Date(detail.lastRefreshAt).toLocaleString()}</span> : null}
                    </div>
                  </div>
                  <div className="flex shrink-0 flex-wrap items-center justify-end gap-1.5">
                    <Button size="sm" variant="secondary" icon={<RefreshCw className="size-3.5" />} loading={busyAction === "refresh"} onClick={() => void refreshNow()} title={t("Demander à l'agent de mettre à jour cet espace avec les données fraîches.")}>{t("Mettre à jour")}</Button>
                    <Button size="sm" variant="secondary" icon={<Share2 className="size-3.5" />} loading={busyAction === "share"} onClick={() => void share(false)}>{detail.shareToken ? t("Copier le lien") : t("Partager")}</Button>
                    <Button size="sm" variant="ghost" loading={busyAction === "share-edit"} onClick={() => void share(true)} title={t("Copier un lien permettant à un tiers de modifier l'état de cet espace (édition collaborative).")}>{t("Partager en édition")}</Button>
                    {detail.shareToken && (
                      <Button size="sm" variant="ghost" loading={busyAction === "unshare"} onClick={() => void unshare()}>{t("Révoquer")}</Button>
                    )}
                    <Button size="sm" variant="ghost" icon={<History className="size-3.5" />} onClick={() => void openHistory()}>{t("Historique")}</Button>
                    <Button size="sm" variant="secondary" icon={<Pencil className="size-3.5" />} onClick={edit}>{t("Modifier")}</Button>
                    <IconButton label={t("Supprimer")} size="sm" onClick={() => setDeleteTarget(detail)}><Trash2 className="size-4" /></IconButton>
                  </div>
                </div>
                <iframe
                  ref={iframeRef}
                  title={detail.title}
                  sandbox="allow-scripts allow-forms allow-modals allow-popups"
                  srcDoc={doc}
                  className="mt-3 min-h-[420px] w-full flex-1 rounded-[12px] border border-line/70 bg-white"
                />
              </>
            ) : (
              <div className="flex flex-1 items-center justify-center text-sm text-ink-3">{t("Sélectionnez un espace.")}</div>
            )}
          </section>
        </div>
      )}

      {dialog && <SpaceDialog open initial={dialog} onClose={() => setDialog(null)} onSaved={(id) => { setSelected(id); void refresh(); }} />}
      {historyOpen && (
        <Dialog
          open
          onClose={() => setHistoryOpen(false)}
          title={t("Historique des versions")}
          width={560}
          footer={<Button variant="ghost" onClick={() => setHistoryOpen(false)}>{t("Fermer")}</Button>}
        >
          {versions.length === 0 ? (
            <p className="text-sm text-ink-3">{t("Aucune version antérieure enregistrée pour cet espace.")}</p>
          ) : (
            <div className="flex max-h-[360px] flex-col divide-y divide-line/60 overflow-y-auto">
              {versions.map((v) => (
                <div key={v.id} className="flex items-center gap-3 py-2.5 text-sm">
                  <div className="min-w-0 flex-1">
                    <div className="truncate font-medium text-ink">{v.title}</div>
                    <div className="text-xs text-ink-3">{new Date(v.createdAt).toLocaleString()} · {v.author === "user" ? t("Vous") : v.author === "agent" ? t("Agent") : v.author} · {Math.max(1, Math.round(v.bytes / 1024))} Ko</div>
                  </div>
                  <Button size="sm" variant="secondary" onClick={() => void restoreVersion(v.id)}>{t("Restaurer")}</Button>
                </div>
              ))}
            </div>
          )}
        </Dialog>
      )}
      <Confirm
        open={!!deleteTarget}
        title={t("Supprimer cet espace ?")}
        body={deleteTarget?.title}
        confirmLabel={t("Supprimer")}
        danger
        onCancel={() => setDeleteTarget(null)}
        onConfirm={() => void remove()}
      />
    </div>
  );
}
