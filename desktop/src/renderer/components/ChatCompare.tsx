import { Copy, Loader2 } from "lucide-react";
import { useEffect, useState } from "react";
import { t } from "@shared/i18n";
import type { Job } from "@shared/types";
import { call } from "../lib/api";
import { setState, useUi } from "../lib/store";
import { Dialog } from "./Overlay";
import { Button, Pill, Spinner } from "./ui";
import { AnswerBody, copyText } from "../screens/ChatResult";

const DONE = new Set(["completed", "failed", "cancelled", "needs_review"]);

function useCompareJob(id: string) {
  const [job, setJob] = useState<Job | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const load = async () => {
      try {
        const r = await call<{ job: Job | null }>("job.get", { jobId: id }, { quiet: true });
        if (!live) return;
        setJob(r.job ?? null);
        setError(null);
        if (!r.job || !DONE.has(r.job.state)) timer = setTimeout(load, 700);
      } catch (e) {
        if (!live) return;
        setError((e as Error).message);
        timer = setTimeout(load, 1200);
      }
    };
    void load();
    return () => {
      live = false;
      if (timer) clearTimeout(timer);
    };
  }, [id]);
  return { job, error };
}

function stateLabel(state: string | undefined): string {
  if (state === "completed") return "Terminé";
  if (state === "failed") return "Échoué";
  if (state === "cancelled") return "Annulé";
  if (!state) return "Chargement…";
  return "En cours";
}

function CompareSide({ label, model, jobId, error }: { label: string; model: string; jobId: string; error: string | null }) {
  const { job } = useCompareJob(jobId);
  const stream = useUi((s) => s.jobStreams[jobId] ?? "");
  const done = !!job && DONE.has(job.state);
  const text = job?.resultText ?? stream;
  const running = !done && job?.state !== "failed" && job?.state !== "cancelled";
  return (
    <section className="flex min-w-0 flex-col gap-2 rounded-[12px] border border-line bg-surface/60 p-3" aria-label={`${label} ${model}`}>
      <header className="flex flex-wrap items-center gap-2">
        <span className="text-xs font-semibold uppercase tracking-wide text-ink-3">{label}</span>
        <Pill tone={job?.state === "completed" ? "ok" : job?.state === "failed" || job?.state === "cancelled" ? "danger" : "attention"}>
          {job?.state === "completed" ? t("Terminé") : job?.state === "failed" ? t("Échoué") : job?.state === "cancelled" ? t("Annulé") : job?.state ? t("En cours") : t("Chargement…")}
        </Pill>
        {running && <Loader2 className="size-3.5 animate-spin text-accent-ink" aria-hidden />}
      </header>
      <div className="min-w-0">
        <div className="truncate font-mono text-xs font-medium text-ink" title={model}>{model}</div>
        {job?.remoteModel && job.remoteModel !== model && <div className="truncate font-mono text-[11px] text-ink-3" title={t("Modèle ayant répondu")}>{t("Réponse par {model}", { model: job.remoteModel })}</div>}
      </div>
      {error && <p className="text-sm text-danger-ink">{error}</p>}
      {job?.state === "failed" ? (
        <p className="rounded-[10px] bg-danger-soft px-3 py-2 text-sm text-danger-ink">{job.errorMessage ? t(job.errorMessage) : t("Échec de la génération")}</p>
      ) : text ? (
        <div className="max-h-[46vh] overflow-y-auto rounded-[10px] bg-canvas/60 px-3 py-2.5 text-sm">
          {done && job?.state === "completed" ? <AnswerBody text={text} clamp={false} /> : <pre className="whitespace-pre-wrap break-words font-sans text-sm leading-6 text-ink" data-selectable>{text}</pre>}
        </div>
      ) : (
        <div className="flex min-h-[120px] items-center justify-center"><Spinner label={job?.state === "queued" ? t("En file d'attente…") : t("En attente de la réponse…")} /></div>
      )}
      {text && (
        <div>
          <Button size="sm" variant="ghost" icon={<Copy className="size-3.5" />} onClick={() => copyText(text, t("Réponse copiée"))}>{t("Copier")}</Button>
        </div>
      )}
    </section>
  );
}

/** Comparateur de modèles : deux réponses au même prompt, côte à côte, en streaming. */
export function ChatCompareDialog() {
  const compare = useUi((s) => s.compare);
  if (!compare) return null;
  const close = () => setState({ compare: null });
  return (
    <Dialog
      open
      onClose={close}
      title={t("Comparateur de modèles")}
      width={1000}
      footer={<Button variant="primary" onClick={close}>{t("Fermer")}</Button>}
    >
      <p className="text-sm text-ink-2">{t("Même question envoyée à deux modèles dans deux conversations séparées ; les réponses arrivent en direct.")}</p>
      <div className="mt-2 rounded-[10px] bg-ink/5 px-3 py-2 text-sm text-ink" data-selectable>{compare.prompt}</div>
      <div className="mt-4 grid grid-cols-1 gap-4 md:grid-cols-2">
        <CompareSide label={t("Modèle A")} model={compare.modelA} jobId={compare.a} error={null} />
        <CompareSide label={t("Modèle B")} model={compare.modelB} jobId={compare.b} error={null} />
      </div>
    </Dialog>
  );
}
