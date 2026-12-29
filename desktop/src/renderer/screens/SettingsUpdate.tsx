import { useCallback, useEffect, useState } from "react";
import { Download, ExternalLink, RefreshCw, Save } from "lucide-react";
import { t } from "@shared/i18n";
import { call } from "../lib/api";
import { pushToast, useUi } from "../lib/store";
import { Button, Field, Pill, TextInput } from "../components/ui";

export function useUpdateDot(): boolean {
  return useUi((s) => !!s.snap?.update?.available);
}

interface UpdateUiStatus {
  current: string;
  checking: boolean;
  checkedAt: number | null;
  error: string | null;
  latest: { version: string; url: string | null; sha256: string | null; bytes: number | null; notes?: { en?: string; vi?: string }[]; page: string | null } | null;
  available: boolean;
  installable: boolean;
  download: { state: string; received: number; total: number; error: string | null; path?: string | null };
  config?: { manifestUrl: string; hasToken: boolean };
}

export function UpdateCard() {
  const [status, setStatus] = useState<UpdateUiStatus | null>(null);
  const [config, setConfig] = useState<{ manifestUrl: string; hasToken: boolean }>({ manifestUrl: "", hasToken: false });
  const [url, setUrl] = useState("");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const [s, c] = await Promise.all([
        call<UpdateUiStatus>("update.status", {}, { quiet: true }),
        call<{ manifestUrl: string; hasToken: boolean }>("update.config", {}, { quiet: true }),
      ]);
      setStatus(s);
      setConfig(c);
      setUrl((cur) => cur || c.manifestUrl || "");
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const run = async (label: string, fn: () => Promise<unknown>, okTitle: string) => {
    setBusy(label);
    try {
      await fn();
      pushToast({ tone: "ok", title: okTitle }, 4000);
      await refresh();
    } catch (e) {
      pushToast({ tone: "danger", title: (e as Error).message }, 7000);
    } finally {
      setBusy(null);
    }
  };

  const saveConfig = () => run(
    "save",
    () => call("update.saveConfig", { manifestUrl: url.trim(), token: token.trim() }),
    t("Configuration de mise à jour enregistrée"),
  );
  const check = () => run("check", () => call("update.check", {}), t("Vérification terminée"));
  const download = () => run("download", () => call("update.download", {}), t("Mise à jour téléchargée"));
  const install = () => run("install", () => call("update.install", {}), t("Mise à jour installée — redémarrez Wroom"));
  const openPage = () => run("open", () => call("update.openPage", {}), t("Page de publication ouverte"));

  if (!status) return null;
  const notes = (status.latest?.notes ?? []).map((n) => n.en || n.vi || "").filter(Boolean).join("\n").trim();

  return (
    <section className="glass-card mb-4 rounded-lg p-5" data-testid="update-card">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 className="text-md font-semibold text-ink">{t("Mises à jour")}</h2>
          <p className="mt-1 text-sm text-ink-2">{t("Vérifie GitHub Releases ou un manifeste JSON, télécharge avec vérification SHA-256 et installe le paquet Arch via pkexec pacman.")}</p>
        </div>
        <Pill tone={status.available ? "attention" : status.error ? "danger" : "ok"}>
          {status.available ? `${t("Version")} ${status.latest?.version} ${t("disponible")}` : status.error ? t("Erreur") : t("À jour")}
        </Pill>
      </div>
      <div className="mt-4 flex flex-col gap-3">
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
          <Field label={t("URL du manifeste (GitHub Releases API ou JSON)")} htmlFor="upd-url" hint={t("Ex. https://api.github.com/repos/actionazero/wroom/releases/latest")}>
            <TextInput id="upd-url" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://api.github.com/repos/actionazero/wroom/releases/latest" />
          </Field>
          <Field label={t("Jeton GitHub (optionnel, dépôt privé)")} htmlFor="upd-token" hint={config.hasToken ? t("Un jeton est enregistré dans le trousseau (laisser vide pour conserver).") : t("Stocké dans le trousseau système.")}>
            <TextInput id="upd-token" type="password" value={token} onChange={(e) => setToken(e.target.value)} placeholder="ghp_…" autoComplete="off" />
          </Field>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant="secondary" icon={<Save className="size-3.5" />} loading={busy === "save"} onClick={() => void saveConfig()}>{t("Enregistrer la configuration")}</Button>
          <Button size="sm" icon={<RefreshCw className="size-3.5" />} loading={busy === "check"} onClick={() => void check()}>{t("Vérifier maintenant")}</Button>
          {status.available && !!(status.latest?.url) && (
            <Button size="sm" variant="secondary" icon={<Download className="size-3.5" />} loading={busy === "download"} onClick={() => void download()}>{t("Télécharger")}</Button>
          )}
          {status.download?.path && status.installable && (
            <Button size="sm" variant="primary" loading={busy === "install"} onClick={() => void install()}>{t("Installer et redémarrer")}</Button>
          )}
          {status.latest?.page && (
            <Button size="sm" variant="ghost" icon={<ExternalLink className="size-3.5" />} loading={busy === "open"} onClick={() => void openPage()}>{t("Page de publication")}</Button>
          )}
        </div>
        {status.error && <p className="text-sm text-danger-ink" role="alert">{status.error}</p>}
        {status.latest?.version && (
          <div className="rounded-[12px] bg-ink/5 p-3 text-sm text-ink-2">
            <div className="font-medium text-ink">{t("Dernière version")} : {status.latest.version} {status.available ? t("(disponible)") : t("(à jour)")}</div>
            {notes && <pre className="mt-1 max-h-32 overflow-auto whitespace-pre-wrap font-sans text-xs leading-relaxed text-ink-2">{notes.slice(0, 1500)}</pre>}
            {status.download?.path && <p className="mt-1 break-all font-mono text-xs text-ink-3">{status.download.path}</p>}
          </div>
        )}
      </div>
    </section>
  );
}
