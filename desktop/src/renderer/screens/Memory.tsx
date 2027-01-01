import { Brain, MapPin, Pencil, Plus, RefreshCw, Save, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { formatDateTime } from "@shared/format";
import { t } from "@shared/i18n";
import { call } from "../lib/api";
import { pushToast } from "../lib/store";
import { Confirm, Dialog } from "../components/Overlay";
import { Button, Field, IconButton, Pill, Spinner, TextInput } from "../components/ui";

export interface MemoryItem {
  id: number;
  ts: number;
  text: string;
  tags: string;
  embedded?: boolean;
}

export interface MemoryLocation {
  label: string;
  lat?: number | null;
  lon?: number | null;
  source?: string;
  resolvedAt?: number | null;
  hasCoordinates?: boolean;
}

export interface MemoryOverview {
  preferences: string;
  interests: string;
  location: MemoryLocation;
  memories: MemoryItem[];
}

function Card({ title, sub, icon, actions, children }: { title: string; sub?: string; icon?: React.ReactNode; actions?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className="glass-card mb-4 rounded-lg p-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <h2 className="flex items-center gap-2 text-md font-semibold text-ink">
            {icon}
            {title}
          </h2>
          {sub && <p className="mt-1 text-sm text-ink-2">{sub}</p>}
        </div>
        {actions}
      </div>
      <div className="mt-4 flex flex-col gap-3">{children}</div>
    </section>
  );
}

function locationSourceLabel(source?: string): string {
  if (source === "ip") return t("Détectée par IP (mise en cache)");
  if (source === "manual") return t("Enregistrée manuellement");
  return t("Non définie");
}

export function MemorySettings() {
  const [loading, setLoading] = useState(true);
  const [overview, setOverview] = useState<MemoryOverview | null>(null);
  const [prefsDraft, setPrefsDraft] = useState("");
  const [interestsDraft, setInterestsDraft] = useState("");
  const [locationDraft, setLocationDraft] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [memoryDialog, setMemoryDialog] = useState<{ id?: number; text: string; tags: string } | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<MemoryItem | null>(null);
  const [clearAllOpen, setClearAllOpen] = useState(false);

  const refresh = useCallback(async () => {
    try {
      const data = await call<MemoryOverview>("memory.overview", {}, { quiet: true });
      setOverview(data);
      setPrefsDraft(data.preferences ?? "");
      setInterestsDraft(data.interests ?? "");
      setLocationDraft(data.location?.label ?? "");
    } catch {
      /* toast shown by call() */
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const saveSetting = async (key: "userPreferences" | "userInterests" | "userLocation", value: string, label: string) => {
    setBusy(key);
    try {
      await call("agent.settingsSet", { key, value });
      pushToast({ tone: "ok", title: label }, 2500);
      await refresh();
    } catch {
      /* toast shown */
    } finally {
      setBusy(null);
    }
  };

  const deleteMemory = async () => {
    if (!deleteTarget) return;
    setBusy("delete-memory");
    try {
      await call("memory.delete", { id: deleteTarget.id }, { quiet: true });
      pushToast({ tone: "ok", title: t("Souvenir supprimé") }, 2500);
      setDeleteTarget(null);
      await refresh();
    } catch {
      /* toast shown */
    } finally {
      setBusy(null);
    }
  };

  const clearAll = async () => {
    setBusy("clear-all");
    try {
      await call("memory.clearAll", {}, { quiet: true });
      pushToast({ tone: "ok", title: t("Toute la mémoire a été effacée") }, 3500);
      setClearAllOpen(false);
      await refresh();
    } catch {
      /* toast shown */
    } finally {
      setBusy(null);
    }
  };

  if (loading && !overview) {
    return <div className="flex justify-center py-12"><Spinner label={t("Chargement…")} /></div>;
  }
  if (!overview) {
    return (
      <Card title={t("Mémoire")} sub={t("Impossible de lire la mémoire pour l'instant.")}>
        <div><Button size="sm" variant="secondary" icon={<RefreshCw className="size-4" />} onClick={() => void refresh()}>{t("Actualiser")}</Button></div>
      </Card>
    );
  }

  const location = overview.location ?? { label: "" };
  const hasCoords = location.hasCoordinates ?? (location.lat != null && location.lon != null);
  const memories = overview.memories ?? [];

  return (
    <div data-testid="memory-settings">
      <Card
        title={t("Mémoire")}
        sub={t("Ce que Wroom a mémorisé : préférences, intérêts, souvenirs et position utilisés dans les prompts. Chaque modification ou suppression s'applique dès la demande suivante.")}
        icon={<Brain className="size-4 text-accent-ink" aria-hidden />}
        actions={
          <div className="flex flex-wrap items-center gap-2">
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} onClick={() => void refresh()}>{t("Actualiser")}</Button>
            <Button size="sm" variant="ghost" icon={<Trash2 className="size-4" />} loading={busy === "clear-all"} onClick={() => setClearAllOpen(true)}>{t("Tout effacer")}</Button>
          </div>
        }
      >
        <div className="flex flex-wrap items-center gap-2 text-xs text-ink-3">
          <Pill tone={overview.preferences.trim() ? "ok" : "neutral"}>{t("Préférences")} : {overview.preferences.trim() ? t("définies") : t("vides")}</Pill>
          <Pill tone={overview.interests.trim() ? "ok" : "neutral"}>{t("Intérêts")} : {overview.interests.trim() ? t("définis") : t("vides")}</Pill>
          <Pill tone={memories.length ? "ok" : "neutral"}>{t("{count} souvenir(s)", { count: memories.length })}</Pill>
          <Pill tone={location.label.trim() || hasCoords ? "ok" : "neutral"}>{t("Position")} : {location.label.trim() || hasCoords ? locationSourceLabel(location.source) : t("Non définie")}</Pill>
        </div>
      </Card>

      <Card
        title={t("Position")}
        sub={t("Position utilisée automatiquement par places_search et le contexte local (« j'ai faim », « près de moi »). Si elle est vide, Wroom détecte la ville par IP une seule fois puis la met en cache.")}
        icon={<MapPin className="size-4 text-accent-ink" aria-hidden />}
        actions={<Pill tone={location.label.trim() || hasCoords ? "ok" : "neutral"}>{locationSourceLabel(location.source)}</Pill>}
      >
        {location.label.trim() || hasCoords ? (
          <div className="rounded-[12px] border border-line/70 bg-surface/50 p-3 text-sm text-ink-2">
            <div className="font-medium text-ink">{location.label.trim() || t("Coordonnées enregistrées")}</div>
            {hasCoords && (
              <div className="mt-0.5 font-mono text-xs text-ink-3">
                {Number(location.lat).toFixed(4)}, {Number(location.lon).toFixed(4)}
                {location.resolvedAt ? ` · ${formatDateTime(location.resolvedAt)}` : ""}
              </div>
            )}
          </div>
        ) : (
          <p className="text-sm text-ink-3">{t("Aucune position mémorisée pour l'instant.")}</p>
        )}
        <Field label={t("Ville / quartier (position enregistrée)")} htmlFor="memory-location" hint={t("Laisser vide supprime la position ; elle sera redétectée par IP au prochain besoin.")}>
          <TextInput id="memory-location" value={locationDraft} onChange={(e) => setLocationDraft(e.target.value)} placeholder={t("Ex. Rabat, Maroc")} maxLength={200} />
        </Field>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" icon={<Save className="size-3.5" />} loading={busy === "userLocation"} onClick={() => void saveSetting("userLocation", locationDraft.trim(), t("Position enregistrée"))}>{t("Enregistrer la position")}</Button>
          <Button
            size="sm"
            variant="ghost"
            icon={<Trash2 className="size-3.5" />}
            disabled={busy === "userLocation" || (!location.label.trim() && !hasCoords && !locationDraft.trim())}
            aria-label={t("Supprimer la position")}
            onClick={() => void saveSetting("userLocation", "", t("Position supprimée"))}
          >
            {t("Supprimer")}
          </Button>
        </div>
      </Card>

      <Card
        title={t("Préférences")}
        sub={t("Aliments, budget, style, habitudes… injectés dans les prompts de l'agent et de Discuter/Auto. Wroom y ajoute aussi vos préférences exprimées en discussion.")}
      >
        <Field label={t("Préférences personnelles")} htmlFor="memory-preferences">
          <textarea id="memory-preferences" rows={4} value={prefsDraft} onChange={(e) => setPrefsDraft(e.target.value)} maxLength={2000} placeholder={t("Ex. j'aime les restos calmes, budget 150 MAD, pas d'épicé…")} className="w-full rounded-[10px] border border-line-strong bg-surface px-3 py-2 text-sm text-ink focus:outline-none focus-visible:ring-2 focus-visible:ring-accent" />
        </Field>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" icon={<Save className="size-3.5" />} loading={busy === "userPreferences"} onClick={() => void saveSetting("userPreferences", prefsDraft.trim(), t("Préférences enregistrées"))}>{t("Enregistrer les préférences")}</Button>
          <Button
            size="sm"
            variant="ghost"
            icon={<Trash2 className="size-3.5" />}
            disabled={busy === "userPreferences" || (!overview.preferences.trim() && !prefsDraft.trim())}
            aria-label={t("Supprimer les préférences")}
            onClick={() => { setPrefsDraft(""); void saveSetting("userPreferences", "", t("Préférences supprimées")); }}
          >
            {t("Supprimer")}
          </Button>
        </div>
      </Card>

      <Card
        title={t("Intérêts")}
        sub={t("Centres d'intérêt, projets et contexte personnel injectés dans les prompts.")}
      >
        <Field label={t("Intérêts et contexte personnel")} htmlFor="memory-interests">
          <textarea id="memory-interests" rows={4} value={interestsDraft} onChange={(e) => setInterestsDraft(e.target.value)} maxLength={1500} placeholder={t("Ex. passionné de cuisine marocaine, projets web, aime les endroits calmes…")} className="w-full rounded-[10px] border border-line-strong bg-surface px-3 py-2 text-sm text-ink focus:outline-none focus-visible:ring-2 focus-visible:ring-accent" />
        </Field>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" icon={<Save className="size-3.5" />} loading={busy === "userInterests"} onClick={() => void saveSetting("userInterests", interestsDraft.trim(), t("Intérêts enregistrés"))}>{t("Enregistrer les intérêts")}</Button>
          <Button
            size="sm"
            variant="ghost"
            icon={<Trash2 className="size-3.5" />}
            disabled={busy === "userInterests" || (!overview.interests.trim() && !interestsDraft.trim())}
            aria-label={t("Supprimer les intérêts")}
            onClick={() => { setInterestsDraft(""); void saveSetting("userInterests", "", t("Intérêts supprimés")); }}
          >
            {t("Supprimer")}
          </Button>
        </div>
      </Card>

      <Card
        title={t("Souvenirs")}
        sub={t("Souvenirs enregistrés par l'agent (memory_save, réflexion automatique) et utilisés par la mémoire long terme.")}
        actions={<Button size="sm" variant="secondary" icon={<Plus className="size-4" />} onClick={() => setMemoryDialog({ text: "", tags: "" })}>{t("Ajouter un souvenir")}</Button>}
      >
        {memories.length === 0 ? (
          <p className="text-sm text-ink-3">{t("Aucun souvenir enregistré.")}</p>
        ) : (
          <div className="flex flex-col divide-y divide-line/60">
            {memories.map((m) => (
              <div key={m.id} className="flex items-start gap-3 py-2.5">
                <div className="min-w-0 flex-1">
                  <p className="whitespace-pre-wrap text-sm text-ink">{m.text}</p>
                  <p className="mt-0.5 text-xs text-ink-3">
                    {m.tags ? `${m.tags} · ` : ""}
                    {m.embedded ? t("vectorisé") : t("mots-clés")}
                    {m.ts ? ` · ${formatDateTime(m.ts)}` : ""}
                  </p>
                </div>
                <IconButton label={t("Modifier")} size="sm" onClick={() => setMemoryDialog({ id: m.id, text: m.text, tags: m.tags })}><Pencil className="size-4" /></IconButton>
                <IconButton label={t("Supprimer")} size="sm" onClick={() => setDeleteTarget(m)}><Trash2 className="size-4" /></IconButton>
              </div>
            ))}
          </div>
        )}
      </Card>

      {memoryDialog && <MemoryDialog open initial={memoryDialog} onClose={() => setMemoryDialog(null)} onSaved={() => void refresh()} />}
      <Confirm
        open={!!deleteTarget}
        title={t("Supprimer ce souvenir ?")}
        body={deleteTarget?.text}
        confirmLabel={t("Supprimer")}
        danger
        busy={busy === "delete-memory"}
        onCancel={() => setDeleteTarget(null)}
        onConfirm={() => void deleteMemory()}
      />
      <Confirm
        open={clearAllOpen}
        title={t("Tout effacer de la mémoire ?")}
        body={t("Préférences, intérêts, souvenirs et position enregistrée seront supprimés définitivement. La position sera redétectée par IP au prochain besoin.")}
        confirmLabel={t("Tout effacer")}
        danger
        busy={busy === "clear-all"}
        onCancel={() => setClearAllOpen(false)}
        onConfirm={() => void clearAll()}
      />
    </div>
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
          <TextInput id="memory-tags" value={form.tags} onChange={(e) => setForm({ ...form, tags: e.target.value })} placeholder={t("préférences, travail…")} />
        </Field>
        {error && <p className="text-sm text-danger-ink" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}
