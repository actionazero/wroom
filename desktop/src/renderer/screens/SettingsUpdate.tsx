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
  config?: { manifestUrl: string; hasToken: boolean; publicKey?: string; hasPublicKey?: boolean };
  signatureVerified?: boolean;
  justUpdated?: { from: string; to: string; restartRequired?: boolean } | null;
  rollback?: { ok: boolean; version?: string | null; reason?: string | null };
}

export function UpdateCard() {
  const [status, setStatus] = useState<UpdateUiStatus | null>(null);
  const [config, setConfig] = useState<{ manifestUrl: string; hasToken: boolean; publicKey?: string; hasPublicKey?: boolean }>({ manifestUrl: "", hasToken: false });
  const [url, setUrl] = useState("");
  const [token, setToken] = useState("");
  const [publicKey, setPublicKey] = useState("");
  const [busy, setBusy] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const [s, c] = await Promise.all([
        call<UpdateUiStatus>("update.status", {}, { quiet: true }),
        call<{ manifestUrl: string; hasToken: boolean; publicKey?: string; hasPublicKey?: boolean }>("update.config", {}, { quiet: true }),
      ]);
      setStatus(s);
      setConfig(c);
      setUrl((cur) => cur || c.manifestUrl || "");
      setPublicKey((cur) => cur || c.publicKey || "");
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
    () => call("update.saveConfig", { manifestUrl: url.trim(), token: token.trim(), publicKey: publicKey.trim() }),
    t("Configuration de mise à jour enregistrée"),
  );
  const check = () => run("check", () => call("update.check", {}), t("Vérification terminée"));
  const download = () => run("download", () => call("update.download", {}), t("Mise à jour téléchargée"));
  const install = () => run("install", () => call("update.install", {}), t("Mise à jour installée — redémarrez Wroom"));
  const rollback = () => run("rollback", () => call("update.rollback", {}), t("Retour arrière effectué — redémarrez Wroom"));
  const dismissUpdated = () => run("dismiss", () => call("update.dismissJustUpdated", {}), t("Notification masquée"));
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
          <Field label={t("Clé publique Ed25519 de signature (64 caractères hex, optionnel)")} htmlFor="upd-pubkey" hint={config.hasPublicKey ? t("Clé épinglée : les manifestes non signés ou mal signés sont refusés.") : t("Laissez vide pour accepter les manifestes non signés. Collez UPDATE_PUBLIC_KEY.txt généré localement pour exiger la signature.")}>
            <TextInput id="upd-pubkey" value={publicKey} onChange={(e) => setPublicKey(e.target.value)} placeholder="64 caractères hexadécimaux" className="font-mono text-xs" />
          </Field>
        </div>
        {status.justUpdated && (
          <div className="flex flex-wrap items-center gap-2 rounded-[12px] bg-ok-soft px-3 py-2 text-sm text-ok-ink">
            <span className="min-w-0 flex-1">{t("Mise à jour installée ({to}) — redémarrez Wroom pour l'utiliser.", { to: status.justUpdated.to })}</span>
            <Button size="sm" variant="ghost" onClick={() => void dismissUpdated()}>{t("Masquer")}</Button>
          </div>
        )}
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant="secondary" icon={<Save className="size-3.5" />} loading={busy === "save"} onClick={() => void saveConfig()}>{t("Enregistrer la configuration")}</Button>
          <Button size="sm" icon={<RefreshCw className="size-3.5" />} loading={busy === "check"} onClick={() => void check()}>{t("Vérifier maintenant")}</Button>
          {status.available && !!(status.latest?.url) && (
            <Button size="sm" variant="secondary" icon={<Download className="size-3.5" />} loading={busy === "download"} onClick={() => void download()}>{t("Télécharger")}</Button>
          )}
          {status.download?.path && status.installable && (
            <Button size="sm" variant="primary" loading={busy === "install"} onClick={() => void install()}>{t("Installer et redémarrer")}</Button>
          )}
          {status.rollback?.ok && (
            <Button size="sm" variant="secondary" loading={busy === "rollback"} onClick={() => void rollback()}>{t("Revenir à {version}", { version: status.rollback.version || "?" })}</Button>
          )}
          {status.latest?.page && (
            <Button size="sm" variant="ghost" icon={<ExternalLink className="size-3.5" />} loading={busy === "open"} onClick={() => void openPage()}>{t("Page de publication")}</Button>
          )}
        </div>
        {status.error && <p className="text-sm text-danger-ink" role="alert">{status.error}</p>}
        {status.latest?.version && (
          <div className="rounded-[12px] bg-ink/5 p-3 text-sm text-ink-2">
            <div className="flex flex-wrap items-center gap-2 font-medium text-ink">
              <span>{t("Dernière version")} : {status.latest.version} {status.available ? t("(disponible)") : t("(à jour)")}</span>
              {config.hasPublicKey && <Pill tone={status.signatureVerified ? "ok" : "attention"}>{status.signatureVerified ? t("Signature vérifiée") : t("Signature non vérifiée")}</Pill>}
            </div>
            {notes && <pre className="mt-1 max-h-32 overflow-auto whitespace-pre-wrap font-sans text-xs leading-relaxed text-ink-2">{notes.slice(0, 1500)}</pre>}
            {status.download?.path && <p className="mt-1 break-all font-mono text-xs text-ink-3">{status.download.path}</p>}
          </div>
        )}
      </div>
    </section>
  );
}
