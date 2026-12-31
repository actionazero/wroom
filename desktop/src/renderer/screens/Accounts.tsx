import { AlertTriangle, CheckCircle2, Cpu, Download, KeyRound, MapPin, Pencil, Plus, RefreshCw, Save, Sparkles, Trash2 } from "lucide-react";
import { AVATARS } from "../lib/ui";
import { useEffect, useState } from "react";
import type { ProviderView } from "@shared/types";
import { t } from "@shared/i18n";
import { call } from "../lib/api";
import { pushToast, useUi, type PullProgress } from "../lib/store";
import { cx } from "../lib/ui";
import { Button, Field, Pill, SectionTitle, Switch, TextInput } from "../components/ui";
import { Confirm, Dialog } from "../components/Overlay";

export function AvatarPicker({ value, onChange }: { value: number; onChange: (v: number) => void }) {
  return (
    <div className="flex flex-wrap gap-2" role="radiogroup" aria-label="Avatar">
      {AVATARS.map((src, i) => (
        <button
          key={i}
          type="button"
          role="radio"
          aria-checked={value === i}
          onClick={() => onChange(i)}
          className={cx("size-11 overflow-hidden rounded-full ring-2 transition-shadow", value === i ? "ring-accent" : "ring-transparent hover:ring-line-strong")}
        >
          <img src={src} alt="" className="size-full object-cover" draggable={false} />
        </button>
      ))}
    </div>
  );
}

const KINDS = ["ollama", "openrouter", "openai"];
const KIND_LABEL: Record<string, string> = {
  ollama: "Ollama (local)",
  openrouter: "OpenRouter (texte, images, vidéos)",
  openai: "Compatible OpenAI (texte, images, vidéos si supportés)",
};

function stateTone(p: ProviderView): "ok" | "danger" | "neutral" {
  if (!p.enabled) return "neutral";
  if (p.state === "ready") return "ok";
  if (p.state === "error") return "danger";
  return "neutral";
}

function stateLabel(p: ProviderView): string {
  if (!p.enabled) return t("Inactif");
  if (p.state === "ready") return t("Prêt");
  if (p.state === "error") return t("Erreur");
  return t("Inconnu");
}

interface FormState {
  id?: string;
  kind: string;
  label: string;
  baseUrl: string;
  apiKey: string;
  clearKey: boolean;
  chatModel: string;
  imageModel: string;
  videoModel: string;
  forceModels: boolean;
  enabled: boolean;
}

function toForm(p: ProviderView | "new"): FormState {
  if (p === "new") {
    return { kind: "openai", label: "", baseUrl: "", apiKey: "", clearKey: false, chatModel: "", imageModel: "", videoModel: "", forceModels: false, enabled: true };
  }
  return {
    id: p.id,
    kind: p.kind,
    label: p.label,
    baseUrl: p.baseUrl,
    apiKey: "",
    clearKey: false,
    chatModel: p.chatModel,
    imageModel: p.imageModel,
    videoModel: p.videoModel,
    forceModels: p.forceModels ?? false,
    enabled: p.enabled,
  };
}

function ProviderForm({ initial, onClose }: { initial: ProviderView | "new"; onClose: () => void }) {
  const [f, setF] = useState<FormState>(() => toForm(initial));
  const [busy, setBusy] = useState(false);
  const editing = initial !== "new";
  const detectedModels = editing ? ((initial as ProviderView).availableModels ?? []) : [];
  const set = (patch: Partial<FormState>) => setF((x) => ({ ...x, ...patch }));
  const canSave = f.label.trim().length > 0 && f.baseUrl.trim().length > 0;
  const submit = async () => {
    if (!canSave || busy) return;
    setBusy(true);
    try {
      await call("provider.save", {
        id: f.id,
        kind: f.kind,
        label: f.label.trim(),
        baseUrl: f.baseUrl.trim(),
        apiKey: f.apiKey.trim() || undefined,
        clearKey: f.clearKey,
        chatModel: f.chatModel.trim(),
        imageModel: f.kind !== "ollama" ? f.imageModel.trim() : "",
        videoModel: f.kind !== "ollama" ? f.videoModel.trim() : "",
        forceModels: f.forceModels,
        enabled: f.enabled,
      });
      pushToast({ tone: "ok", title: t("Fournisseur enregistré") }, 3000);
      onClose();
    } catch {
      /* toast shown by call() */
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      onClose={busy ? () => undefined : onClose}
      title={editing ? t("Modifier") : t("Ajouter un fournisseur")}
      width={580}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>
            {t("Annuler")}
          </Button>
          <Button variant="primary" onClick={() => void submit()} loading={busy} disabled={!canSave}>
            {t("Enregistrer")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <Field label={t("Type")} htmlFor="prov-kind">
          <select
            id="prov-kind"
            value={f.kind}
            onChange={(e) => {
              const kind = e.target.value;
              set({ kind, baseUrl: f.baseUrl || (kind === "ollama" ? "http://127.0.0.1:11434" : kind === "openrouter" ? "https://openrouter.ai/api/v1" : "") });
            }}
            className="h-10 rounded-[10px] border border-line-strong bg-surface px-3 text-base text-ink focus:outline-none"
          >
            {KINDS.map((k) => (
              <option key={k} value={k}>
                {t(KIND_LABEL[k])}
              </option>
            ))}
          </select>
        </Field>
        <Field label={t("Nom du fournisseur")} htmlFor="prov-label">
          <TextInput id="prov-label" value={f.label} onChange={(e) => set({ label: e.target.value })} placeholder={t("Ex. OpenRouter")} autoComplete="off" />
        </Field>
        <Field label={t("URL de base")} htmlFor="prov-url">
          <TextInput id="prov-url" value={f.baseUrl} onChange={(e) => set({ baseUrl: e.target.value })} placeholder={f.kind === "ollama" ? "http://127.0.0.1:11434" : "https://…/v1"} autoComplete="off" spellCheck={false} />
        </Field>
        {f.kind !== "ollama" && (
          <Field label={t("Clé API")} htmlFor="prov-key" hint={editing && !f.clearKey ? t("Laissez vide pour ne pas modifier") : t("Les clés API sont stockées localement dans vos données Wroom.")}>
            <TextInput id="prov-key" type="password" value={f.apiKey} onChange={(e) => set({ apiKey: e.target.value, clearKey: false })} autoComplete="off" spellCheck={false} disabled={f.clearKey} />
          </Field>
        )}
        {editing && f.kind !== "ollama" && (
          <label className="flex items-center gap-2 text-sm text-ink-2">
            <input type="checkbox" checked={f.clearKey} onChange={(e) => set({ clearKey: e.target.checked, apiKey: "" })} />
            {t("Effacer la clé enregistrée")}
          </label>
        )}
        <Field label={t("Modèle de chat")} htmlFor="prov-chat" hint={detectedModels.length > 0 ? t("{count} modèles détectés — saisissez ou choisissez dans la liste", { count: detectedModels.length }) : undefined}>
          <TextInput id="prov-chat" value={f.chatModel} onChange={(e) => set({ chatModel: e.target.value })} placeholder="gemma4:e2b" autoComplete="off" spellCheck={false} list="prov-chat-models" />
          <datalist id="prov-chat-models">
            {detectedModels.map((m) => <option key={m} value={m} />)}
          </datalist>
        </Field>
        {f.kind !== "ollama" && (
          <>
            <Field label={t("Modèle d'image")} htmlFor="prov-img" hint={t("Laisser vide si le fournisseur ne génère pas d'images.")}>
              <TextInput id="prov-img" value={f.imageModel} onChange={(e) => set({ imageModel: e.target.value })} placeholder="google/gemini-3.1-flash-image" autoComplete="off" spellCheck={false} list="prov-img-models" />
              <datalist id="prov-img-models">
                {detectedModels.map((m) => <option key={m} value={m} />)}
              </datalist>
            </Field>
            <Field label={t("Modèle vidéo")} htmlFor="prov-vid" hint={t("Laisser vide si le fournisseur ne génère pas de vidéos.")}>
              <TextInput id="prov-vid" value={f.videoModel} onChange={(e) => set({ videoModel: e.target.value })} placeholder="meta/muse-video-2" autoComplete="off" spellCheck={false} list="prov-vid-models" />
              <datalist id="prov-vid-models">
                {detectedModels.map((m) => <option key={m} value={m} />)}
              </datalist>
            </Field>
          </>
        )}
        <div className="flex items-start justify-between gap-3 rounded-[12px] bg-ink/5 p-3">
          <div className="min-w-0 flex-1">
            <div className="text-sm font-medium text-ink">{t("Forcer les modèles")}</div>
            <p className="mt-0.5 text-xs text-ink-2">{t("Utilise les noms saisis même s'ils ne figurent pas dans la liste détectée par le fournisseur. Utile pour les passerelles qui ne publient pas /models ou pour forcer un modèle image/vidéo.")}</p>
          </div>
          <Switch checked={f.forceModels} onChange={(v) => set({ forceModels: v })} label={t("Forcer les modèles")} />
        </div>
        <div className="flex items-center justify-between gap-3">
          <span className="text-sm font-medium text-ink">{t("Actif")}</span>
          <Switch checked={f.enabled} onChange={(v) => set({ enabled: v })} label={t("Actif")} />
        </div>
      </div>
    </Dialog>
  );
}

interface DetectionResult {
  providerId: string;
  models: string[];
  chat: string[];
  image: string[];
  video: string[];
  count: number;
  detectedAt: number;
  provider?: ProviderView;
}

function ModelPickerDialog({ provider, detection, onClose }: { provider: ProviderView; detection: DetectionResult; onClose: () => void }) {
  const nonOllama = provider.kind !== "ollama";
  const [chatModel, setChatModel] = useState(provider.chatModel || detection.chat[0] || "");
  const [imageModel, setImageModel] = useState(provider.imageModel);
  const [videoModel, setVideoModel] = useState(provider.videoModel);
  const [forceModels, setForceModels] = useState(provider.forceModels ?? false);
  const [busy, setBusy] = useState(false);
  const matches = (wanted: string) => {
    const w = wanted.trim();
    if (!w) return true;
    if (provider.kind === "ollama") {
      return detection.models.some((m) => m === w || m === `${w}:latest` || m.split(":")[0] === w);
    }
    return detection.models.some((m) => m === w || m.toLowerCase() === w.toLowerCase());
  };
  const missing = [chatModel, ...(nonOllama ? [imageModel, videoModel] : [])].map((m) => m.trim()).filter((m) => m && !matches(m));

  const save = async () => {
    if (busy) return;
    setBusy(true);
    try {
      const payload: Record<string, unknown> = { id: provider.id, chatModel: chatModel.trim(), forceModels };
      if (nonOllama) {
        payload.imageModel = imageModel.trim();
        payload.videoModel = videoModel.trim();
      }
      await call("provider.setModels", payload);
      pushToast({ tone: "ok", title: t("Modèles enregistrés") }, 3000);
      onClose();
    } catch {
      /* toast shown */
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onClose={busy ? () => undefined : onClose}
      title={`${t("Modèles détectés")} — ${provider.label}`}
      width={620}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>{t("Annuler")}</Button>
          <Button variant="primary" onClick={() => void save()} loading={busy}>{t("Enregistrer les modèles")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <div className="flex flex-wrap items-center gap-2 text-sm text-ink-2">
          <Pill tone="ok">{t("{count} modèles détectés", { count: detection.count })}</Pill>
          <Pill tone="neutral">{t("chat : {n}", { n: detection.chat.length })}</Pill>
          {nonOllama && <Pill tone="neutral">{t("image : {n}", { n: detection.image.length })}</Pill>}
          {nonOllama && <Pill tone="neutral">{t("vidéo : {n}", { n: detection.video.length })}</Pill>}
        </div>
        <Field label={t("Modèle de chat")} htmlFor="detect-chat" hint={t("Choisissez dans la liste détectée ou saisissez un autre nom.")}>
          <TextInput id="detect-chat" value={chatModel} onChange={(e) => setChatModel(e.target.value)} list="detect-chat-list" autoComplete="off" spellCheck={false} />
          <datalist id="detect-chat-list">
            {detection.chat.map((m) => <option key={m} value={m} />)}
          </datalist>
        </Field>
        {nonOllama && (
          <>
            <Field label={t("Modèle d'image")} htmlFor="detect-image" hint={detection.image.length ? t("{n} modèles image détectés (laisser vide si non utilisé)", { n: detection.image.length }) : t("Aucun modèle image détecté — saisissez un nom ou laissez vide.")}>
              <TextInput id="detect-image" value={imageModel} onChange={(e) => setImageModel(e.target.value)} list="detect-image-list" autoComplete="off" spellCheck={false} />
              <datalist id="detect-image-list">
                {detection.image.map((m) => <option key={m} value={m} />)}
              </datalist>
            </Field>
            <Field label={t("Modèle vidéo")} htmlFor="detect-video" hint={detection.video.length ? t("{n} modèles vidéo détectés (laisser vide si non utilisé)", { n: detection.video.length }) : t("Aucun modèle vidéo détecté — saisissez un nom ou laissez vide.")}>
              <TextInput id="detect-video" value={videoModel} onChange={(e) => setVideoModel(e.target.value)} list="detect-video-list" autoComplete="off" spellCheck={false} />
              <datalist id="detect-video-list">
                {detection.video.map((m) => <option key={m} value={m} />)}
              </datalist>
            </Field>
          </>
        )}
        {missing.length > 0 && !forceModels && (
          <p className="rounded-[10px] bg-attention-soft px-3 py-2 text-xs text-ink" role="alert">
            {t("Ces modèles ne figurent pas dans la liste détectée : {list}. Choisissez un modèle détecté ou activez « Forcer les modèles ».", { list: missing.join(", ") })}
          </p>
        )}
        <div className="flex items-start justify-between gap-3 rounded-[12px] bg-ink/5 p-3">
          <div className="min-w-0 flex-1">
            <div className="text-sm font-medium text-ink">{t("Forcer les modèles")}</div>
            <p className="mt-0.5 text-xs text-ink-2">{t("Utilise ces noms même s'ils ne figurent pas dans la liste détectée (le test de connexion ne les rejette plus).")}</p>
          </div>
          <Switch checked={forceModels} onChange={setForceModels} label={t("Forcer les modèles")} />
        </div>
      </div>
    </Dialog>
  );
}

function PullDialog({ provider, onClose }: { provider: ProviderView; onClose: () => void }) {
  const progress = useUi((s) => s.pulls[provider.id]) as PullProgress | undefined;
  const [model, setModel] = useState(provider.chatModel || "gemma4:e2b");
  const [starting, setStarting] = useState(false);
  const active = !!progress && !progress.done;
  const start = async () => {
    if (!model.trim() || starting || active) return;
    setStarting(true);
    try {
      await call("provider.pullModel", { id: provider.id, model: model.trim() });
    } catch {
      /* toast shown */
    } finally {
      setStarting(false);
    }
  };
  const percent = progress && progress.total > 0 ? Math.min(100, Math.round((progress.completed / progress.total) * 100)) : null;
  return (
    <Dialog
      open
      onClose={onClose}
      title={t("Télécharger un modèle Ollama")}
      width={540}
      footer={
        progress?.done && !progress.error ? (
          <Button variant="primary" onClick={onClose}>
            {t("Fermer")}
          </Button>
        ) : (
          <>
            <Button variant="ghost" onClick={onClose}>
              {t("Fermer")}
            </Button>
            <Button variant="primary" icon={<Download className="size-4" />} loading={starting || active} disabled={!model.trim() || active} onClick={() => void start()}>
              {t("Télécharger")}
            </Button>
          </>
        )
      }
    >
      <div className="flex flex-col gap-4">
        <p className="text-sm text-ink-2">{t("Le modèle sera installé dans Ollama (service local) et défini comme modèle de chat de ce fournisseur.")}</p>
        <Field label={t("Nom du modèle (ex. gemma4:e2b)")} htmlFor="pull-model">
          <TextInput id="pull-model" value={model} onChange={(e) => setModel(e.target.value)} list="ollama-models" disabled={active} autoComplete="off" spellCheck={false} />
          <datalist id="ollama-models">
            {["gemma4:e2b", "gemma3:4b", "qwen3:4b", "mistral:7b", "llama3.2:3b", "nomic-embed-text"].map((m) => (
              <option key={m} value={m} />
            ))}
          </datalist>
        </Field>
        <p className="text-xs text-ink-3">{t("Modèles suggérés : gemma4:e2b (rapide, français), gemma3:4b, qwen3:4b, mistral:7b, nomic-embed-text (mémoire/embeddings).")}</p>
        {progress && (
          <div className="rounded-[12px] bg-surface/70 p-3 ring-1 ring-line">
            {progress.error ? (
              <p className="text-sm text-danger-ink">
                {t("Échec du téléchargement")} : {progress.error}
              </p>
            ) : progress.done ? (
              <p className="flex items-center gap-2 text-sm font-medium text-ok-ink">
                <CheckCircle2 className="size-4" aria-hidden />
                {t("Modèle téléchargé : {model}", { model: progress.model })}
              </p>
            ) : (
              <>
                <p className="text-sm text-ink">
                  {percent !== null ? t("Téléchargement… {percent} %", { percent }) : t("Téléchargement… {status}", { status: progress.status })}
                </p>
                {percent !== null && (
                  <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-ink/10" aria-hidden>
                    <div className="h-full rounded-full bg-accent transition-[width]" style={{ width: `${percent}%` }} />
                  </div>
                )}
              </>
            )}
          </div>
        )}
      </div>
    </Dialog>
  );
}

function PlacesCard() {
  const [status, setStatus] = useState<{ configured: boolean; keyHint: string | null; provider: string } | null>(null);
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    void call<{ configured: boolean; keyHint: string | null; provider: string }>("agent.placesStatus", {}, { quiet: true }).then(
      (r) => live && setStatus(r),
      () => live && setStatus({ configured: false, keyHint: null, provider: "openstreetmap" }),
    );
    return () => {
      live = false;
    };
  }, []);
  const save = async (apiKey: string) => {
    setBusy(true);
    try {
      const r = await call<{ configured: boolean; keyHint: string | null; provider: string }>("agent.placesSetKey", { apiKey });
      setStatus(r);
      setKey("");
      pushToast({ tone: "ok", title: apiKey ? t("Clé Google Places enregistrée") : t("Clé Google Places retirée") }, 3000);
    } catch {
      /* toast */
    } finally {
      setBusy(false);
    }
  };
  return (
    <section className="glass-card mt-5 rounded-lg p-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <MapPin className="size-4 text-ink-2" aria-hidden />
            <h2 className="text-base font-semibold text-ink">{t("Lieux — Google Places (optionnel)")}</h2>
            <Pill tone={status?.configured ? "ok" : "neutral"}>
              {status?.configured ? t("Clé configurée") : t("OpenStreetMap (sans notes/avis)")}
            </Pill>
          </div>
          <p className="mt-1 text-sm text-ink-2">
            {t("Avec une clé Google Places, les recherches de lieux (Discuter, Auto et Agent) affichent la note, les avis, « ouvert maintenant » et le niveau de prix. Sans clé, Wroom utilise OpenStreetMap (gratuit, sans notes/avis). La clé reste dans le trousseau système.")}
          </p>
        </div>
      </div>
      <div className="mt-3 flex flex-wrap items-end gap-2">
        <div className="min-w-[240px] flex-1">
          <Field label={t("Clé API Google Places")} htmlFor="places-key">
            <TextInput
              id="places-key"
              type="password"
              value={key}
              onChange={(e) => setKey(e.target.value)}
              placeholder={status?.configured && status.keyHint ? t("Clé configurée ({hint}) — laisser vide pour conserver", { hint: status.keyHint }) : "AIza…"}
              autoComplete="off"
            />
          </Field>
        </div>
        <Button size="sm" icon={<Save className="size-3.5" />} loading={busy} disabled={!key.trim()} onClick={() => void save(key.trim())}>
          {t("Enregistrer la clé")}
        </Button>
        {status?.configured && (
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => void save("")}>
            {t("Retirer la clé")}
          </Button>
        )}
      </div>
      <p className="mt-2 text-xs text-ink-3">{t("Activez « Places API (New) » dans Google Cloud et restreignez la clé à cette API. Repli automatique sur OpenStreetMap en cas d'erreur ou de quota.")}</p>
    </section>
  );
}

export function Accounts() {
  const providers = useUi((s) => s.snap?.providers ?? []);
  const [editing, setEditing] = useState<ProviderView | "new" | null>(null);
  const [deleting, setDeleting] = useState<ProviderView | null>(null);
  const [testing, setTesting] = useState<string | null>(null);
  const [detecting, setDetecting] = useState<string | null>(null);
  const [picker, setPicker] = useState<{ provider: ProviderView; detection: DetectionResult } | null>(null);
  const [removing, setRemoving] = useState(false);
  const [pulling, setPulling] = useState<ProviderView | null>(null);

  const test = async (p: ProviderView) => {
    setTesting(p.id);
    try {
      const r = await call<ProviderView>("provider.test", { id: p.id }, { quiet: true });
      if (r.state === "ready") pushToast({ tone: "ok", title: `${p.label} — ${t("Connexion réussie")}`, body: r.latencyMs != null ? `${t("Latence")} ${r.latencyMs} ms` : undefined }, 3500);
      else pushToast({ tone: "danger", title: `${p.label} — ${t("Échec du test")}`, body: r.lastError ?? undefined }, 7000);
    } catch (e) {
      pushToast({ tone: "danger", title: `${p.label} — ${t("Échec du test")}`, body: e instanceof Error ? e.message : String(e) }, 6000);
    } finally {
      setTesting(null);
    }
  };

  const detectModels = async (p: ProviderView) => {
    setDetecting(p.id);
    try {
      const r = await call<DetectionResult>("provider.detectModels", { id: p.id });
      setPicker({ provider: r.provider ?? p, detection: r });
      pushToast({ tone: "ok", title: `${p.label} — ${t("Modèles détectés")}`, body: t("{count} modèles disponibles", { count: r.count }) }, 3500);
    } catch {
      /* toast shown */
    } finally {
      setDetecting(null);
    }
  };

  const remove = async () => {
    if (!deleting || removing) return;
    setRemoving(true);
    try {
      await call("provider.remove", { id: deleting.id });
      pushToast({ tone: "ok", title: t("Fournisseur supprimé") }, 3000);
      setDeleting(null);
    } catch {
      /* toast */
    } finally {
      setRemoving(false);
    }
  };

  return (
    <div className="scroll-area h-full min-w-0 max-w-full overflow-y-auto overflow-x-hidden px-6 pb-10 pt-4">
      <SectionTitle
        actions={
          <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => setEditing("new")}>
            {t("Ajouter un fournisseur")}
          </Button>
        }
        sub={t("Configurez les moteurs qui font tourner Wroom : Ollama en local pour le texte, OpenRouter pour les images et vidéos, ou toute API compatible OpenAI.")}
        help={false}
      >
        {t("Fournisseurs & moteurs")}
      </SectionTitle>

      {providers.length === 0 ? (
        <div className="glass-card mt-6 flex flex-col items-center rounded-lg px-6 py-12 text-center">
          <Cpu className="size-8 text-ink-3" aria-hidden />
          <p className="mt-3 text-base font-medium text-ink">{t("Aucun fournisseur configuré")}</p>
          <p className="mt-1 text-sm text-ink-2">{t("Ajoutez Ollama ou une clé API pour commencer à générer.")}</p>
          <Button className="mt-4" variant="primary" icon={<Plus className="size-4" />} onClick={() => setEditing("new")}>
            {t("Ajouter un fournisseur")}
          </Button>
        </div>
      ) : (
        <div className="mt-5 grid gap-4">
          {providers.map((p) => {
            const tone = stateTone(p);
            const isLocal = p.kind === "ollama";
            return (
              <div key={p.id} className="glass-card rounded-lg p-5">
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-base font-semibold text-ink">{p.label}</span>
                      <Pill tone={tone} icon={tone === "ok" ? <CheckCircle2 className="size-3.5" /> : tone === "danger" ? <AlertTriangle className="size-3.5" /> : undefined}>
                        {stateLabel(p)}
                      </Pill>
                      <span className="rounded-full bg-ink/5 px-2.5 py-0.5 text-xs text-ink-2">{t(KIND_LABEL[p.kind] ?? p.kind)}</span>
                      {p.forceModels && <Pill tone="attention">{t("Modèles forcés")}</Pill>}
                    </div>
                    <div className="mt-1 truncate font-mono text-xs text-ink-3">{p.baseUrl}</div>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    {p.kind === "ollama" && (
                      <Button size="sm" icon={<Download className="size-4" />} onClick={() => setPulling(p)}>
                        {t("Télécharger un modèle")}
                      </Button>
                    )}
                    <Button size="sm" variant="secondary" icon={<Sparkles className="size-4" />} loading={detecting === p.id} disabled={p.kind !== "ollama" && !p.hasKey} onClick={() => void detectModels(p)}>
                      {t("Détecter les modèles")}
                    </Button>
                    <Button size="sm" icon={<RefreshCw className={cx("size-4", testing === p.id && "animate-spin")} />} loading={testing === p.id} disabled={!p.enabled} onClick={() => void test(p)}>
                      {t("Tester")}
                    </Button>
                    <Button size="sm" variant="ghost" icon={<Pencil className="size-4" />} onClick={() => setEditing(p)}>
                      {t("Modifier")}
                    </Button>
                    <Button size="sm" variant="ghost" icon={<Trash2 className="size-4" />} onClick={() => setDeleting(p)}>
                      {t("Supprimer")}
                    </Button>
                  </div>
                </div>
                <div className="mt-4 grid gap-2 text-sm sm:grid-cols-2 lg:grid-cols-4">
                  <div className="rounded-[12px] bg-surface/60 px-3 py-2 ring-1 ring-line">
                    <div className="text-xs text-ink-3">{t("Modèle de chat")}</div>
                    <div className="truncate font-mono text-xs text-ink">{p.chatModel || t("Aucun modèle")}</div>
                  </div>
                  {p.kind !== "ollama" && (
                    <>
                      <div className="rounded-[12px] bg-surface/60 px-3 py-2 ring-1 ring-line">
                        <div className="text-xs text-ink-3">{t("Modèle d'image")}</div>
                        <div className="truncate font-mono text-xs text-ink">{p.imageModel || t("Aucun modèle")}</div>
                      </div>
                      <div className="rounded-[12px] bg-surface/60 px-3 py-2 ring-1 ring-line">
                        <div className="text-xs text-ink-3">{t("Modèle vidéo")}</div>
                        <div className="truncate font-mono text-xs text-ink">{p.videoModel || t("Aucun modèle")}</div>
                      </div>
                    </>
                  )}
                  <div className="rounded-[12px] bg-surface/60 px-3 py-2 ring-1 ring-line">
                    <div className="text-xs text-ink-3">{t("Clé API")}</div>
                    <div className="flex items-center gap-1.5 truncate text-xs text-ink">
                      {isLocal ? (
                        <span className="text-ink-2">{t("Local")}</span>
                      ) : p.hasKey ? (
                        <>
                          <KeyRound className="size-3.5 text-ok-ink" aria-hidden />
                          <span>{t("Clé API configurée")}{p.keyHint ? ` (${p.keyHint})` : ""}</span>
                        </>
                      ) : (
                        <span className="text-attention-ink">{t("Aucune clé API")}</span>
                      )}
                    </div>
                  </div>
                </div>
                <div className="mt-3 flex flex-wrap items-center gap-2 text-xs text-ink-3">
                  <Sparkles className="size-3.5 shrink-0" aria-hidden />
                  {p.modelsCheckedAt ? (
                    <span>
                      {t("{count} modèles détectés", { count: p.availableModels?.length ?? 0 })} · {new Date(p.modelsCheckedAt).toLocaleString()}
                    </span>
                  ) : (
                    <span>{t("Modèles non détectés — cliquez sur « Détecter les modèles ».")}</span>
                  )}
                  {p.modelsError && <span className="text-danger-ink">{p.modelsError}</span>}
                </div>
                {(p.lastError || p.lastCheckAt) && (
                  <p className={cx("mt-2 text-xs", p.lastError ? "text-danger-ink" : "text-ink-3")}>
                    {p.lastError ? p.lastError : `${t("Dernier test")} : ${new Date(p.lastCheckAt!).toLocaleTimeString()}`}
                  </p>
                )}
              </div>
            );
          })}
        </div>
      )}

      <PlacesCard />

      <p className="mt-5 flex items-center gap-2 text-xs text-ink-3">
        <Sparkles className="size-3.5" aria-hidden />
        {t("Les clés API sont stockées localement dans vos données Wroom.")}
      </p>

      {editing && <ProviderForm initial={editing} onClose={() => setEditing(null)} />}
      {picker && <ModelPickerDialog provider={picker.provider} detection={picker.detection} onClose={() => setPicker(null)} />}
      {pulling && <PullDialog provider={pulling} onClose={() => setPulling(null)} />}
      <Confirm
        open={!!deleting}
        title={t("Supprimer ce fournisseur ?")}
        body={deleting ? `${deleting.label} — ${t("Les tâches en attente utiliseront un autre fournisseur compatible.")}` : undefined}
        confirmLabel={t("Supprimer")}
        cancelLabel={t("Annuler")}
        danger
        busy={removing}
        onCancel={() => setDeleting(null)}
        onConfirm={() => void remove()}
      />
    </div>
  );
}
