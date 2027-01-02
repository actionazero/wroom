import { useCallback, useEffect, useMemo, useState } from "react";
import { AlertTriangle, CheckCircle2, Download, KeyRound, Lock, RefreshCw, Save, ShieldCheck, Trash2, Upload } from "lucide-react";
import { t } from "@shared/i18n";
import { formatBytes, formatDateTime } from "@shared/format";
import { call } from "../lib/api";
import { pushToast } from "../lib/store";
import { Confirm } from "../components/Overlay";
import { Button, Field, Pill, TextInput } from "../components/ui";

type VaultStatus = {
  available?: boolean;
  error?: string;
  mode?: string;
  locked?: boolean;
  autoLockMinutes?: number;
  backend?: string;
  keyring?: boolean;
  path?: string;
  entries?: number;
  vaultEntries?: number;
  systemEntries?: number;
  updatedAt?: number | null;
  warning?: string | null;
};

type VaultItem = {
  id: string;
  scope: string;
  kind: string;
  ownerId?: string;
  field?: string;
  label: string;
  present: boolean;
  createdAt?: number | null;
  updatedAt?: number | null;
  lastUsedAt?: number | null;
  useCount?: number;
  bytes?: number;
};

type Integrity = { ok: boolean; checked: number; vaultChecked?: number; skippedLocked?: number; complete?: boolean; errors?: { id: string; error: string }[] };

const KNOWN_LABELS: Record<string, string> = {
  "agentDbKey": "Clé de chiffrement de la base",
  "workspaceDbKey": "Clé de chiffrement du workspace",
  "auditHmacKey": "Clé HMAC du journal d'audit",
  "browserProfileKey": "Clé du profil navigateur",
  "backupPassphrase": "Mot de passe des sauvegardes",
  "atRestPassphrase": "Ancienne phrase du coffre au repos",
  "update:token": "Jeton des mises à jour",
  "webPushVapidPrivate": "Clé privée Web Push",
  "googlePlacesApiKey": "Clé Google Places",
  "provenanceCertPem": "Certificat C2PA",
  "provenanceKeyPem": "Clé privée C2PA",
};

function itemLabel(item: VaultItem): string {
  const known = KNOWN_LABELS[item.id];
  if (known) return t(known);
  return item.label || item.id;
}

function kindLabel(kind: string): string {
  switch (kind) {
    case "connector":
      return t("Connecteur");
    case "mcp":
      return t("Serveur MCP");
    case "provider":
      return t("Fournisseur");
    case "system":
      return t("Système");
    default:
      return t("Global");
  }
}

export function ConnectionsVault({ onChanged }: { onChanged?: () => void }) {
  const [status, setStatus] = useState<VaultStatus | null>(null);
  const [items, setItems] = useState<VaultItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [unlockPass, setUnlockPass] = useState("");
  const [newPass, setNewPass] = useState("");
  const [changePass, setChangePass] = useState("");
  const [disablePass, setDisablePass] = useState("");
  const [exportPass, setExportPass] = useState("");
  const [importPass, setImportPass] = useState("");
  const [importBlob, setImportBlob] = useState("");
  const [importName, setImportName] = useState("");
  const [integrity, setIntegrity] = useState<Integrity | null>(null);
  const [editId, setEditId] = useState<string | null>(null);
  const [editValue, setEditValue] = useState("");
  const [deleteTarget, setDeleteTarget] = useState<VaultItem | null>(null);
  const [deleting, setDeleting] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [st, list] = await Promise.all([
        call<VaultStatus>("vaultConnections.status", {}, { quiet: true }),
        call<{ items: VaultItem[] }>("vaultConnections.list", {}, { quiet: true }),
      ]);
      setStatus(st);
      setItems(list.items ?? []);
    } catch {
      /* toast */
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const locked = !!status?.locked;
  const passphraseMode = status?.mode === "passphrase";
  const warning = status?.warning ?? (status?.available === false ? status?.error : null);
  const filtered = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return items;
    return items.filter((it) => `${itemLabel(it)} ${it.id} ${it.kind} ${it.field ?? ""}`.toLowerCase().includes(q));
  }, [items, filter]);

  const run = async (key: string, fn: () => Promise<void>) => {
    setBusy(key);
    try {
      await fn();
    } catch {
      /* toast handled by call */
    } finally {
      setBusy(null);
    }
  };

  const unlock = () =>
    run("unlock", async () => {
      const st = await call<VaultStatus>("vaultConnections.unlock", { passphrase: unlockPass });
      setStatus(st);
      setUnlockPass("");
      setIntegrity(null);
      pushToast({ tone: "ok", title: t("Coffre de connexions déverrouillé") }, 3000);
      await load();
      onChanged?.();
    });

  const lock = () =>
    run("lock", async () => {
      const st = await call<VaultStatus>("vaultConnections.lock", {}, { quiet: true });
      setStatus(st);
      setEditId(null);
      setIntegrity(null);
      pushToast({ tone: "ok", title: t("Coffre de connexions verrouillé") }, 3000);
      await load();
      onChanged?.();
    });

  const enablePassphrase = () =>
    run("enable", async () => {
      if (newPass.trim().length < 8) {
        pushToast({ tone: "danger", title: t("La phrase secrète doit contenir au moins 8 caractères.") }, 4000);
        return;
      }
      const st = await call<VaultStatus>("vaultConnections.enablePassphrase", { passphrase: newPass.trim() }, { quiet: true });
      setStatus(st);
      setNewPass("");
      pushToast({ tone: "ok", title: t("Protection par phrase secrète activée") }, 3500);
      await load();
    });

  const changePassphrase = () =>
    run("change", async () => {
      if (changePass.trim().length < 8) {
        pushToast({ tone: "danger", title: t("La phrase secrète doit contenir au moins 8 caractères.") }, 4000);
        return;
      }
      const st = await call<VaultStatus>("vaultConnections.enablePassphrase", { passphrase: changePass.trim() }, { quiet: true });
      setStatus(st);
      setChangePass("");
      pushToast({ tone: "ok", title: t("Phrase secrète du coffre modifiée") }, 3500);
      await load();
    });

  const disablePassphrase = () =>
    run("disable", async () => {
      const st = await call<VaultStatus>("vaultConnections.disablePassphrase", { passphrase: disablePass });
      setStatus(st);
      setDisablePass("");
      pushToast({ tone: "ok", title: t("Phrase secrète désactivée : déverrouillage automatique rétabli") }, 4000);
      await load();
      onChanged?.();
    });

  const setAutoLock = (minutes: number) =>
    run("autolock", async () => {
      const st = await call<VaultStatus>("vaultConnections.setAutoLock", { minutes }, { quiet: true });
      setStatus(st);
      pushToast({ tone: "ok", title: minutes === 0 ? t("Verrouillage automatique désactivé") : t("Verrouillage automatique après {minutes} min", { minutes }) }, 3000);
    });

  const verify = () =>
    run("verify", async () => {
      const r = await call<Integrity>("vaultConnections.verify", {}, { quiet: true });
      setIntegrity(r);
      pushToast({ tone: r.ok ? "ok" : "danger", title: r.ok ? t("Intégrité du coffre vérifiée : {count} secret(s)", { count: r.checked }) : t("Anomalie détectée dans le coffre") }, 4000);
    });

  const saveSecret = (item: VaultItem) =>
    run(`save-${item.id}`, async () => {
      if (!editValue.trim()) {
        pushToast({ tone: "danger", title: t("La valeur du secret ne peut pas être vide.") }, 4000);
        return;
      }
      await call("vaultConnections.setSecret", { id: item.id, value: editValue.trim() });
      setEditId(null);
      setEditValue("");
      pushToast({ tone: "ok", title: item.present ? t("Secret mis à jour") : t("Secret enregistré dans le coffre") }, 3000);
      await load();
      onChanged?.();
    });

  const confirmDelete = () => {
    if (!deleteTarget) return;
    const target = deleteTarget;
    setDeleting(true);
    void call("vaultConnections.deleteSecret", { id: target.id })
      .then(async () => {
        setDeleteTarget(null);
        pushToast({ tone: "ok", title: t("Secret supprimé du coffre") }, 3000);
        await load();
        onChanged?.();
      })
      .catch(() => undefined)
      .finally(() => setDeleting(false));
  };

  const exportVault = () =>
    run("export", async () => {
      if (exportPass.trim().length < 8) {
        pushToast({ tone: "danger", title: t("Le mot de passe d'export doit contenir au moins 8 caractères.") }, 4000);
        return;
      }
      const r = await call<{ filename: string; mime: string; data: string; count: number }>("vaultConnections.export", { passphrase: exportPass.trim() });
      const blob = new Blob([r.data], { type: r.mime || "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = r.filename;
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      setExportPass("");
      pushToast({ tone: "ok", title: t("{count} secret(s) exporté(s) (chiffré)", { count: r.count }), body: r.filename }, 5000);
    });

  const pickImportFile = async (file: File | undefined) => {
    if (!file) return;
    try {
      const text = await file.text();
      setImportBlob(text);
      setImportName(file.name);
    } catch {
      pushToast({ tone: "danger", title: t("Lecture du fichier impossible") }, 4000);
    }
  };

  const importVault = () =>
    run("import", async () => {
      if (!importBlob.trim() || importPass.trim().length < 8) {
        pushToast({ tone: "danger", title: t("Choisissez un export et saisissez son mot de passe.") }, 4000);
        return;
      }
      const r = await call<{ result: { imported: number; updated: number; skipped: number }; status: VaultStatus }>("vaultConnections.import", { blob: importBlob, passphrase: importPass.trim() });
      setImportBlob("");
      setImportName("");
      setImportPass("");
      setStatus(r.status);
      pushToast({ tone: "ok", title: t("Coffre importé : {imported} ajouté(s), {updated} mis à jour, {skipped} ignoré(s)", { imported: r.result.imported, updated: r.result.updated, skipped: r.result.skipped }) }, 6000);
      await load();
      onChanged?.();
    });

  return (
    <div className="flex flex-col gap-3" data-testid="connections-vault">
      <section className="glass-card rounded-lg p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="text-md font-semibold text-ink">{t("Coffre de connexions")}</h2>
              <Pill tone={status?.available === false ? "danger" : locked ? "attention" : "ok"} icon={<ShieldCheck className="size-3.5" aria-hidden />}>
                {locked ? t("Verrouillé") : t("Déverrouillé")}
              </Pill>
              <Pill tone="neutral">{passphraseMode ? t("Phrase secrète") : t("Déverrouillage automatique")}</Pill>
              <Pill tone={status?.backend === "os" ? "ok" : "attention"}>
                {status?.backend === "os" ? t("Trousseau système") : t("Fichier local (600)")}
              </Pill>
            </div>
            <p className="mt-1 text-sm text-ink-2">
              {t("Chiffrement AES-256-GCM des secrets de connexion (connecteurs, MCP, fournisseurs, webhooks). Les clés de chiffrement de la base et le secret d'audit restent dans la zone système, déverrouillée automatiquement.")}
            </p>
          </div>
          <div className="flex shrink-0 flex-wrap items-center gap-2">
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-3.5" />} onClick={() => void load()}>{t("Actualiser")}</Button>
          </div>
        </div>
        {warning && (
          <div className="mt-3 flex items-start gap-2 rounded-[10px] border border-attention/40 bg-attention/10 px-3 py-2 text-xs text-ink-2">
            <AlertTriangle className="mt-0.5 size-4 shrink-0 text-attention-ink" aria-hidden />
            <span>{t(warning)}</span>
          </div>
        )}
        <div className="mt-3 flex flex-wrap gap-2 text-xs">
          <Pill tone="neutral">{t("{count} secret(s) · {vault} coffre · {system} système", { count: status?.entries ?? 0, vault: status?.vaultEntries ?? 0, system: status?.systemEntries ?? 0 })}</Pill>
          {status?.updatedAt ? <Pill tone="neutral">{t("Mis à jour {when}", { when: formatDateTime(status.updatedAt) })}</Pill> : null}
        </div>
        {status?.path && <p className="mt-2 break-all font-mono text-[11px] text-ink-3">{status.path}</p>}

        {passphraseMode && locked && (
          <div className="mt-4 flex flex-wrap items-end gap-2 rounded-[12px] border border-line/70 bg-ink/[0.02] p-3">
            <Field label={t("Phrase secrète du coffre")} htmlFor="vault-unlock-pass">
              <TextInput id="vault-unlock-pass" type="password" value={unlockPass} onChange={(e) => setUnlockPass(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") void unlock(); }} className="h-9 min-w-[240px]" placeholder={t("Saisissez votre phrase secrète")} />
            </Field>
            <Button size="sm" icon={<KeyRound className="size-3.5" />} loading={busy === "unlock"} disabled={!unlockPass.trim()} onClick={() => void unlock()}>{t("Déverrouiller")}</Button>
          </div>
        )}

        {!locked && (
          <div className="mt-4 flex flex-wrap items-end gap-3">
            {passphraseMode && (
              <div className="flex items-end gap-2">
                <Field label={t("Verrouillage automatique")} htmlFor="vault-autolock">
                  <select
                    id="vault-autolock"
                    value={status?.autoLockMinutes ?? 15}
                    onChange={(e) => void setAutoLock(Number(e.target.value))}
                    className="h-9 rounded-[10px] border border-line-strong bg-surface px-2.5 text-sm text-ink"
                  >
                    <option value={0}>{t("Jamais")}</option>
                    <option value={5}>{t("5 min")}</option>
                    <option value={15}>{t("15 min")}</option>
                    <option value={30}>{t("30 min")}</option>
                    <option value={60}>{t("60 min")}</option>
                  </select>
                </Field>
                <Button size="sm" variant="secondary" icon={<Lock className="size-3.5" />} loading={busy === "lock"} onClick={() => void lock()}>{t("Verrouiller maintenant")}</Button>
              </div>
            )}
            <Button size="sm" variant="secondary" icon={<CheckCircle2 className="size-3.5" />} loading={busy === "verify"} onClick={() => void verify()}>{t("Vérifier l'intégrité")}</Button>
          </div>
        )}
        {integrity && (
          <p className={`mt-2 text-xs ${integrity.ok ? "text-ink-2" : "text-danger-ink"}`} data-testid="vault-integrity">
            {integrity.ok
              ? t("Intégrité OK : {checked} secret(s) vérifié(s).", { checked: integrity.checked })
              : t("Intégrité en échec : {count} anomalie(s).", { count: integrity.errors?.length ?? 0 })}
            {integrity.skippedLocked ? ` · ${t("{count} secret(s) non vérifié(s) tant que le coffre est verrouillé.", { count: integrity.skippedLocked })}` : ""}
          </p>
        )}
      </section>

      {!locked && (
        <div className="grid grid-cols-1 gap-3 lg:grid-cols-2">
          <section className="glass-card rounded-lg p-5">
            <h3 className="text-sm font-semibold text-ink">{passphraseMode ? t("Modifier la phrase secrète") : t("Protéger par une phrase secrète")}</h3>
            <p className="mt-1 text-xs text-ink-2">
              {passphraseMode
                ? t("La clé maîtresse est chiffrée avec Argon2id. En mode phrase secrète, le coffre démarre verrouillé et se verrouille aussi après la durée d'inactivité choisie.")
                : t("Par défaut, la clé maîtresse reste au trousseau système pour un déverrouillage automatique (service 24/7). Activez une phrase secrète pour exiger un déverrouillage manuel.")}
            </p>
            <div className="mt-3 flex flex-wrap items-end gap-2">
              <Field label={passphraseMode ? t("Nouvelle phrase secrète") : t("Phrase secrète (8 caractères minimum)")} htmlFor="vault-new-pass">
                <TextInput id="vault-new-pass" type="password" value={passphraseMode ? changePass : newPass} onChange={(e) => (passphraseMode ? setChangePass(e.target.value) : setNewPass(e.target.value))} className="h-9 min-w-[220px]" />
              </Field>
              <Button size="sm" icon={<ShieldCheck className="size-3.5" />} loading={busy === "enable" || busy === "change"} onClick={() => void (passphraseMode ? changePassphrase() : enablePassphrase())}>
                {passphraseMode ? t("Modifier la phrase") : t("Activer la phrase secrète")}
              </Button>
            </div>
          </section>
          <section className="glass-card rounded-lg p-5">
            <h3 className="text-sm font-semibold text-ink">{t("Désactiver la phrase secrète")}</h3>
            <p className="mt-1 text-xs text-ink-2">{t("Revient au déverrouillage automatique par le trousseau système. La phrase secrète actuelle est demandée.")}</p>
            {passphraseMode ? (
              <div className="mt-3 flex flex-wrap items-end gap-2">
                <Field label={t("Phrase secrète actuelle")} htmlFor="vault-disable-pass">
                  <TextInput id="vault-disable-pass" type="password" value={disablePass} onChange={(e) => setDisablePass(e.target.value)} className="h-9 min-w-[220px]" />
                </Field>
                <Button size="sm" variant="ghost" loading={busy === "disable"} disabled={!disablePass} onClick={() => void disablePassphrase()}>{t("Désactiver")}</Button>
              </div>
            ) : (
              <p className="mt-3 text-xs text-ink-3">{t("La phrase secrète n'est pas activée.")}</p>
            )}
          </section>
          <section className="glass-card rounded-lg p-5">
            <h3 className="text-sm font-semibold text-ink">{t("Exporter le coffre (chiffré)")}</h3>
            <p className="mt-1 text-xs text-ink-2">{t("Sauvegarde chiffrée AES-256-GCM (clé dérivée par Argon2id) de tous les secrets du coffre et des clés système.")}</p>
            <div className="mt-3 flex flex-wrap items-end gap-2">
              <Field label={t("Mot de passe d'export (8 caractères minimum)")} htmlFor="vault-export-pass">
                <TextInput id="vault-export-pass" type="password" value={exportPass} onChange={(e) => setExportPass(e.target.value)} className="h-9 min-w-[220px]" />
              </Field>
              <Button size="sm" variant="secondary" icon={<Download className="size-3.5" />} loading={busy === "export"} onClick={() => void exportVault()}>{t("Exporter")}</Button>
            </div>
          </section>
          <section className="glass-card rounded-lg p-5">
            <h3 className="text-sm font-semibold text-ink">{t("Importer un coffre chiffré")}</h3>
            <p className="mt-1 text-xs text-ink-2">{t("Fusionne les secrets d'un export Wroom : les valeurs plus récentes remplacent les existantes, les plus anciennes sont ignorées.")}</p>
            <div className="mt-3 flex flex-wrap items-center gap-2">
              <label className="inline-flex cursor-pointer items-center gap-2 rounded-full border border-line px-3 py-1.5 text-xs text-ink-2 hover:text-ink">
                <Upload className="size-3.5" aria-hidden />
                {importName || t("Choisir un fichier d'export")}
                <input type="file" accept="application/json,.json" className="sr-only" onChange={(e) => { void pickImportFile(e.target.files?.[0]); e.target.value = ""; }} />
              </label>
              <TextInput type="password" aria-label={t("Mot de passe d'import")} placeholder={t("Mot de passe d'import")} value={importPass} onChange={(e) => setImportPass(e.target.value)} className="h-9 min-w-[180px]" />
              <Button size="sm" variant="secondary" icon={<Upload className="size-3.5" />} loading={busy === "import"} disabled={!importBlob || importPass.trim().length < 8} onClick={() => void importVault()}>{t("Importer")}</Button>
            </div>
          </section>
        </div>
      )}

      <section className="glass-card rounded-lg p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h3 className="text-sm font-semibold text-ink">{t("Secrets du coffre")}</h3>
            <p className="mt-0.5 text-xs text-ink-2">{t("Les valeurs ne sont jamais affichées en clair. Mettez à jour un secret pour le faire tourner, ou révoquez-le.")}</p>
          </div>
          <TextInput value={filter} onChange={(e) => setFilter(e.target.value)} placeholder={t("Filtrer les secrets…")} aria-label={t("Filtrer les secrets")} className="h-9 w-56" />
        </div>
        {locked && (
          <p className="mt-3 rounded-[10px] border border-attention/40 bg-attention/10 px-3 py-2 text-xs text-ink-2">
            {t("Coffre verrouillé : les secrets sont chiffrés et ne peuvent être ni utilisés ni modifiés avant déverrouillage.")}
          </p>
        )}
        {loading ? (
          <p className="mt-4 text-sm text-ink-3">{t("Chargement…")}</p>
        ) : filtered.length === 0 ? (
          <p className="mt-4 text-sm text-ink-3">{items.length === 0 ? t("Aucun secret dans le coffre.") : t("Aucun secret ne correspond au filtre.")}</p>
        ) : (
          <div className="mt-3 flex flex-col divide-y divide-line/60">
            {filtered.map((item) => {
              const system = item.scope === "system" || item.kind === "system";
              const editing = editId === item.id;
              return (
                <div key={item.id} data-testid={`vault-secret-${item.id}`} className="flex flex-wrap items-start gap-3 py-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="text-sm font-medium text-ink">{itemLabel(item)}</span>
                      <Pill tone="neutral">{kindLabel(item.kind)}</Pill>
                      <Pill tone={item.present ? "ok" : "attention"}>{item.present ? t("Défini") : t("Non défini")}</Pill>
                      {system && <Pill tone="neutral">{t("Zone système")}</Pill>}
                    </div>
                    <p className="mt-0.5 break-all font-mono text-[11px] text-ink-3">{item.id}</p>
                    <p className="mt-0.5 text-[11px] text-ink-3">
                      {item.present
                        ? [
                            item.createdAt ? t("Créé {when}", { when: formatDateTime(item.createdAt) }) : null,
                            item.updatedAt ? t("Mis à jour {when}", { when: formatDateTime(item.updatedAt) }) : null,
                            item.useCount ? t("Utilisé {count} fois", { count: item.useCount }) : t("Jamais utilisé"),
                            item.lastUsedAt ? t("Dernière utilisation {when}", { when: formatDateTime(item.lastUsedAt) }) : null,
                            item.bytes ? formatBytes(item.bytes) : null,
                          ].filter(Boolean).join(" · ")
                        : t("Emplacement disponible pour ce connecteur.")}
                    </p>
                    {editing && (
                      <div className="mt-2 flex flex-wrap items-center gap-2">
                        <TextInput
                          type="password"
                          autoFocus
                          aria-label={t("Nouvelle valeur pour {label}", { label: itemLabel(item) })}
                          placeholder={t("Nouvelle valeur (jamais affichée)")}
                          value={editValue}
                          onChange={(e) => setEditValue(e.target.value)}
                          onKeyDown={(e) => { if (e.key === "Enter") void saveSecret(item); }}
                          className="h-9 min-w-[240px] flex-1"
                        />
                        <Button size="sm" icon={<Save className="size-3.5" />} loading={busy === `save-${item.id}`} disabled={!editValue.trim()} onClick={() => void saveSecret(item)}>{t("Enregistrer")}</Button>
                        <Button size="sm" variant="ghost" onClick={() => { setEditId(null); setEditValue(""); }}>{t("Annuler")}</Button>
                      </div>
                    )}
                  </div>
                  {!locked && !system && !editing && (
                    <div className="flex shrink-0 items-center gap-2">
                      <Button
                        size="sm"
                        variant="secondary"
                        icon={<KeyRound className="size-3.5" />}
                        onClick={() => { setEditId(item.id); setEditValue(""); }}
                      >
                        {item.present ? t("Mettre à jour") : t("Définir")}
                      </Button>
                      {item.present && (
                        <Button size="sm" variant="ghost" icon={<Trash2 className="size-3.5" />} onClick={() => setDeleteTarget(item)}>{t("Supprimer")}</Button>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>

      <Confirm
        open={!!deleteTarget}
        title={t("Supprimer ce secret ?")}
        body={deleteTarget ? t("Le secret « {label} » sera révoqué et supprimé du coffre. Le connecteur associé ne pourra plus s'authentifier jusqu'à ce qu'un nouveau secret soit défini.", { label: itemLabel(deleteTarget) }) : undefined}
        confirmLabel={t("Supprimer")}
        danger
        busy={deleting}
        onCancel={() => setDeleteTarget(null)}
        onConfirm={confirmDelete}
      />
    </div>
  );
}
