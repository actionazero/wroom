import { useCallback, useEffect, useState } from "react";
import { Check, Lightbulb, Pencil, Play, Plus, RefreshCw, Save, Sparkles, Target, Trash2, X } from "lucide-react";
import type { Idea } from "@shared/agent";
import { t } from "@shared/i18n";
import { call } from "../lib/api";
import { setPendingAgentSession } from "../lib/agentBridge";
import { setDraft } from "../lib/composer";
import { navigate } from "../lib/router";
import { pushToast } from "../lib/store";
import { Confirm, Dialog } from "../components/Overlay";
import { Button, Field, IconButton, Pill, SectionTitle, Spinner, TextInput } from "../components/ui";

const STATUS_TONE: Record<string, "ok" | "neutral" | "attention"> = { new: "attention", accepted: "ok", done: "neutral", dismissed: "neutral" };
const STATUS_LABEL: Record<string, string> = { new: "Nouvelle", accepted: "Acceptée", done: "Terminée", dismissed: "Ignorée" };

interface IdeaForm {
  id?: string;
  title: string;
  description: string;
  status: string;
}

const EMPTY_FORM: IdeaForm = { title: "", description: "", status: "new" };

function IdeaDialog({ open, initial, onClose, onSaved }: { open: boolean; initial: IdeaForm; onClose: () => void; onSaved: () => void }) {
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
    try {
      await call("idea.save", { id: form.id, title: form.title.trim(), description: form.description.trim(), status: form.status });
      pushToast({ tone: "ok", title: t("Idée enregistrée") }, 2500);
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
      title={form.id ? t("Modifier l'idée") : t("Nouvelle idée")}
      width={520}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>{t("Annuler")}</Button>
          <Button icon={<Save className="size-4" />} loading={busy} onClick={() => void save()}>{t("Enregistrer")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <Field label={t("Titre")} htmlFor="idea-title">
          <TextInput id="idea-title" value={form.title} onChange={(e) => setForm({ ...form, title: e.target.value })} placeholder={t("Ex. Automatiser le suivi des factures")} />
        </Field>
        <Field label={t("Description")} htmlFor="idea-desc">
          <textarea id="idea-desc" rows={5} value={form.description} onChange={(e) => setForm({ ...form, description: e.target.value })} className="w-full rounded-[12px] border border-line-strong bg-surface px-3 py-2 text-sm text-ink focus:outline-none focus-visible:ring-2 focus-visible:ring-accent" />
        </Field>
        {form.id && (
          <Field label={t("Statut")} htmlFor="idea-status">
            <select id="idea-status" value={form.status} onChange={(e) => setForm({ ...form, status: e.target.value })} className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-sm text-ink">
              {Object.entries(STATUS_LABEL).map(([k, v]) => <option key={k} value={k}>{t(v)}</option>)}
            </select>
          </Field>
        )}
        {error && <p className="text-sm text-danger-ink" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}

export function Ideas() {
  const [ideas, setIdeas] = useState<Idea[]>([]);
  const [loading, setLoading] = useState(true);
  const [generating, setGenerating] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [dialog, setDialog] = useState<IdeaForm | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<Idea | null>(null);

  const refresh = useCallback(async () => {
    try {
      const r = await call<{ items: Idea[] }>("idea.list", {}, { quiet: true });
      setIdeas(r.items ?? []);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const generate = async () => {
    setGenerating(true);
    try {
      const r = await call<{ count: number }>("idea.generate", {});
      pushToast({ tone: "ok", title: t("Nouvelles idées proposées"), body: `${r.count}` }, 3500);
      await refresh();
    } catch {
      // toast already shown
    } finally {
      setGenerating(false);
    }
  };

  const setStatus = async (idea: Idea, status: string) => {
    setBusyId(idea.id);
    try {
      await call("idea.save", { id: idea.id, status }, { quiet: true });
      await refresh();
    } finally {
      setBusyId(null);
    }
  };

  const toGoal = async (idea: Idea) => {
    setBusyId(idea.id);
    try {
      await call("goal.save", { title: idea.title, description: idea.description, status: "active", progress: 0, milestones: [] }, { quiet: true });
      await call("idea.save", { id: idea.id, status: "accepted" }, { quiet: true });
      pushToast({ tone: "ok", title: t("Idée convertie en objectif") }, 3000);
      await refresh();
    } finally {
      setBusyId(null);
    }
  };

  const runIdea = async (idea: Idea) => {
    setBusyId(idea.id);
    try {
      const prompt = `Idée à concrétiser : ${idea.title}\n\n${idea.description}\n\nMets-la en œuvre concrètement avec tes outils (demande les approbations nécessaires) et présente le résultat.`;
      const res = await call<{ sessionId?: string }>("agent.start", { prompt, source: "idea" });
      await call("idea.save", { id: idea.id, status: "accepted" }, { quiet: true });
      if (res.sessionId) setPendingAgentSession(res.sessionId);
      setDraft({ kind: "agent" });
      navigate("/studio");
      pushToast({ tone: "ok", title: t("L'agent démarre sur cette idée") }, 3000);
    } catch {
      // toast
    } finally {
      setBusyId(null);
    }
  };

  const remove = async () => {
    if (!deleteTarget) return;
    await call("idea.delete", { id: deleteTarget.id }, { quiet: true }).catch(() => undefined);
    setDeleteTarget(null);
    void refresh();
  };

  return (
    <div className="flex h-full min-h-0 flex-col px-8 pt-6">
      <SectionTitle
        actions={
          <div className="flex items-center gap-2">
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} onClick={() => void refresh()}>{t("Actualiser")}</Button>
            <Button size="sm" variant="secondary" icon={<Sparkles className="size-4" />} loading={generating} onClick={() => void generate()}>{t("Générer des idées")}</Button>
            <Button size="sm" icon={<Plus className="size-4" />} onClick={() => setDialog(EMPTY_FORM)}>{t("Nouvelle idée")}</Button>
          </div>
        }
      >
        {t("Idées & suggestions")}
      </SectionTitle>
      <p className="mt-1 text-sm text-ink-2">{t("Suggestions proactives de l'agent basées sur vos objectifs, souvenirs et conversations récentes. Confiez une idée à l'agent, convertissez-la en objectif ou ignorez-la.")}</p>

      <div className="scroll-area mt-4 min-h-0 flex-1 overflow-y-auto pb-5">
        {loading ? (
          <div className="flex justify-center py-12"><Spinner label={t("Chargement…")} /></div>
        ) : ideas.length === 0 ? (
          <div className="glass-card flex flex-col items-center gap-3 rounded-lg px-6 py-12 text-center">
            <Lightbulb className="size-8 text-ink-3" aria-hidden />
            <div className="text-sm text-ink-2">{t("Aucune idée pour l'instant. Cliquez sur « Générer des idées » ou ajoutez la vôtre.")}</div>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-3 xl:grid-cols-2">
            {ideas.map((idea) => (
              <article key={idea.id} className="glass-card flex flex-col gap-3 rounded-lg p-4">
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <h2 className="text-md font-semibold text-ink">{idea.title}</h2>
                    <div className="mt-1 flex flex-wrap items-center gap-2">
                      <Pill tone={STATUS_TONE[idea.status] ?? "neutral"}>{t(STATUS_LABEL[idea.status] ?? idea.status)}</Pill>
                      <Pill tone="neutral">{idea.source === "agent" ? t("Proposée par l'agent") : t("Manuelle")}</Pill>
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-1">
                    <IconButton label={t("Modifier")} size="sm" onClick={() => setDialog({ id: idea.id, title: idea.title, description: idea.description, status: idea.status })}><Pencil className="size-4" /></IconButton>
                    <IconButton label={t("Supprimer")} size="sm" onClick={() => setDeleteTarget(idea)}><Trash2 className="size-4" /></IconButton>
                  </div>
                </div>
                {idea.description && <p className="whitespace-pre-wrap text-sm text-ink-2">{idea.description}</p>}
                <div className="mt-auto flex flex-wrap items-center gap-2 pt-1">
                  <Button size="sm" icon={<Play className="size-3.5" />} loading={busyId === idea.id} onClick={() => void runIdea(idea)}>{t("Confier à l'agent")}</Button>
                  <Button size="sm" variant="secondary" icon={<Target className="size-3.5" />} disabled={busyId === idea.id} onClick={() => void toGoal(idea)}>{t("Convertir en objectif")}</Button>
                  {idea.status !== "done" && (
                    <Button size="sm" variant="ghost" icon={<Check className="size-3.5" />} disabled={busyId === idea.id} onClick={() => void setStatus(idea, "done")}>{t("Marquer terminée")}</Button>
                  )}
                  {idea.status !== "dismissed" && (
                    <Button size="sm" variant="ghost" icon={<X className="size-3.5" />} disabled={busyId === idea.id} onClick={() => void setStatus(idea, "dismissed")}>{t("Ignorer")}</Button>
                  )}
                </div>
              </article>
            ))}
          </div>
        )}
      </div>

      {dialog && <IdeaDialog open initial={dialog} onClose={() => setDialog(null)} onSaved={() => void refresh()} />}
      <Confirm
        open={!!deleteTarget}
        title={t("Supprimer cette idée ?")}
        body={deleteTarget?.title}
        confirmLabel={t("Supprimer")}
        danger
        onCancel={() => setDeleteTarget(null)}
        onConfirm={() => void remove()}
      />
    </div>
  );
}
