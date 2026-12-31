import { CheckCircle2, ExternalLink, Globe, Send } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import type { Connector } from "@shared/agent";
import type { Asset } from "@shared/types";
import { t } from "@shared/i18n";
import { Dialog } from "../components/Overlay";
import { Button, Segmented, Spinner } from "../components/ui";
import { act, call } from "../lib/api";
import { navigate } from "../lib/router";
import { pushToast } from "../lib/store";
import { thumbUrl } from "../lib/ui";

type Network = "instagram" | "facebook";

interface ApiInfo {
  enabled?: boolean;
  listening?: boolean;
  port?: number;
}

interface TunnelInfo {
  running?: boolean;
  url?: string;
  kind?: string;
  note?: string;
  hasCloudflared?: boolean;
  hasTailscale?: boolean;
}

export interface PublishResult {
  published: boolean;
  network: string;
  connectorId: string;
  connectorLabel?: string;
  assetId?: string;
  kind?: string;
  mediaId?: string | null;
  postId?: string | null;
  permalink?: string | null;
  via?: string;
  at?: number;
}

const INSTAGRAM_MAX = 2200;

/** Publishes one Library asset to Instagram or a Facebook Page through configured connectors. */
export function PublishDialog({ asset, onClose }: { asset: Asset; onClose: () => void }) {
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState(false);
  const [connectors, setConnectors] = useState<Connector[]>([]);
  const [api, setApi] = useState<ApiInfo | null>(null);
  const [tunnel, setTunnel] = useState<TunnelInfo | null>(null);
  const [target, setTarget] = useState<Network>("instagram");
  const [connectorId, setConnectorId] = useState("");
  const [caption, setCaption] = useState(() => asset.prompt.slice(0, INSTAGRAM_MAX));
  const [publicBaseUrl, setPublicBaseUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [activating, setActivating] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<PublishResult | null>(null);

  const loadStatus = useCallback(async () => {
    const [c, a, tu] = await Promise.allSettled([
      call<{ items: Connector[] }>("connector.list", {}, { quiet: true }),
      call<ApiInfo>("api.status", {}, { quiet: true }),
      call<TunnelInfo>("tunnel.status", {}, { quiet: true }),
    ]);
    if (c.status === "fulfilled") setConnectors(c.value.items ?? []);
    if (c.status === "rejected") setLoadError(true);
    else setLoadError(false);
    if (a.status === "fulfilled") setApi(a.value);
    if (tu.status === "fulfilled") setTunnel(tu.value);
  }, []);

  const load = useCallback(async () => {
    setLoading(true);
    await loadStatus();
    setLoading(false);
  }, [loadStatus]);

  useEffect(() => {
    void load();
  }, [load]);

  const usable = useMemo(
    () =>
      connectors.filter(
        (c) =>
          c.enabled !== false &&
          (c.kind === "instagram" || c.kind === "facebook") &&
          (!c.secretsSet || c.secretsSet.includes("token")),
      ),
    [connectors],
  );
  const countFor = (n: Network) => usable.filter((c) => c.kind === n).length;
  const list = useMemo(() => usable.filter((c) => c.kind === target), [usable, target]);
  const connector = list.find((c) => c.id === connectorId) ?? null;

  // Keep the selected network/connector valid as connectors load.
  useEffect(() => {
    const has = (n: Network) => usable.some((c) => c.kind === n);
    if (!has(target)) {
      const first: Network | null = has("instagram") ? "instagram" : has("facebook") ? "facebook" : null;
      if (first) {
        setTarget(first);
        return;
      }
    }
    const current = usable.filter((c) => c.kind === target);
    if (!current.some((c) => c.id === connectorId)) setConnectorId(current[0]?.id ?? "");
  }, [usable, target, connectorId]);

  const enableApi = async () => {
    setActivating(true);
    setError(null);
    try {
      const r = await call<ApiInfo>("api.setEnabled", { enabled: true }, { quiet: true });
      setApi((prev) => ({ ...prev, ...r, enabled: true }));
      if (!r.listening) await loadStatus();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setActivating(false);
    }
  };

  const tooLong = target === "instagram" && caption.length > INSTAGRAM_MAX;
  const customUrl = publicBaseUrl.trim().length > 0;
  const apiListening = api?.listening === true;
  const tailscaleBlocked =
    !customUrl &&
    tunnel !== null &&
    ((tunnel.running === true && tunnel.kind === "tailscale") ||
      (tunnel.running !== true && tunnel.hasCloudflared !== true && tunnel.hasTailscale === true));
  const noTunnelTool =
    !customUrl &&
    tunnel !== null &&
    tunnel.running !== true &&
    !tunnel.hasCloudflared &&
    !tunnel.hasTailscale;
  const tunnelOk =
    customUrl || !tunnel || tunnel.hasCloudflared === true || (tunnel.running === true && tunnel.kind !== "tailscale");
  const instagramReady = apiListening && tunnelOk && !tailscaleBlocked;
  const canPublish =
    !busy && !loading && usable.length > 0 && !!connectorId && !tooLong && (target !== "instagram" || instagramReady);

  const publish = async () => {
    if (!canPublish) return;
    setBusy(true);
    setError(null);
    try {
      const payload: Record<string, unknown> = {
        assetId: asset.id,
        target,
        connectorId,
        caption,
      };
      if (target === "instagram" && customUrl) payload.publicBaseUrl = publicBaseUrl.trim();
      const res = await call<PublishResult>("library.publish", payload, { quiet: true });
      setResult(res);
      const networkLabel = target === "instagram" ? t("Instagram") : t("Facebook");
      pushToast({ tone: "ok", title: t("Publié sur {network}", { network: networkLabel }) }, 4000);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const networkTitle = (network: string) =>
    network === "instagram" ? t("Publié sur Instagram") : t("Publié sur Facebook");

  return (
    <Dialog
      open
      onClose={() => {
        if (!busy) onClose();
      }}
      dismissable={!busy}
      title={t("Publier le média")}
      width={580}
      footer={
        result ? (
          <>
            <Button
              variant="ghost"
              onClick={() => {
                setResult(null);
                setError(null);
              }}
            >
              {t("Publier à nouveau")}
            </Button>
            <Button variant="primary" onClick={onClose}>
              {t("Fermer")}
            </Button>
          </>
        ) : (
          <>
            <Button variant="ghost" disabled={busy} onClick={onClose}>
              {t("Annuler")}
            </Button>
            <Button
              variant="primary"
              icon={<Send className="size-4" />}
              loading={busy}
              disabled={!canPublish}
              onClick={() => void publish()}
            >
              {busy ? t("Publication en cours…") : t("Publier")}
            </Button>
          </>
        )
      }
    >
      <div className="flex flex-col gap-4 text-sm">
        <div className="flex items-center gap-3">
          <img src={thumbUrl(asset.id)} alt="" className="size-16 shrink-0 rounded-[10px] object-cover ring-1 ring-line" />
          <div className="min-w-0">
            <div className="truncate text-sm font-medium text-ink">{asset.prompt}</div>
            <div className="text-xs text-ink-3">
              {asset.kind === "video" ? t("Video") : t("Ảnh")} · {asset.width}×{asset.height}
            </div>
          </div>
        </div>

        {loading ? (
          <div className="flex justify-center py-6">
            <Spinner label={t("Chargement…")} />
          </div>
        ) : result ? (
          <div className="flex flex-col items-center gap-3 py-4 text-center">
            <CheckCircle2 className="size-10 text-ok-ink" />
            <div className="text-lg font-semibold text-ink">{networkTitle(result.network)}</div>
            {result.connectorLabel && <div className="text-sm text-ink-2">{result.connectorLabel}</div>}
            {result.postId ? (
              <div className="text-xs text-ink-3">{t("Identifiant de publication : {id}", { id: result.postId })}</div>
            ) : result.mediaId ? (
              <div className="text-xs text-ink-3">{t("Identifiant du média : {id}", { id: result.mediaId })}</div>
            ) : null}
            {result.permalink && (
              <Button
                icon={<ExternalLink className="size-4" />}
                onClick={() => void act("app.openUrl", { url: result.permalink })}
              >
                {t("Ouvrir la publication")}
              </Button>
            )}
          </div>
        ) : loadError ? (
          <div className="flex flex-col items-start gap-2">
            <p className="text-danger-ink" role="alert">
              {t("Impossible de charger les connecteurs.")}
            </p>
            <Button size="sm" onClick={() => void load()}>
              {t("Réessayer")}
            </Button>
          </div>
        ) : usable.length === 0 ? (
          <div className="flex flex-col items-start gap-3">
            <p className="text-ink-2">
              {t("Aucun connecteur Instagram ou Facebook activé. Configurez-en un dans Connecteurs.")}
            </p>
            <Button
              icon={<ExternalLink className="size-4" />}
              onClick={() => {
                onClose();
                navigate("/connectors");
              }}
            >
              {t("Ouvrir Connecteurs")}
            </Button>
          </div>
        ) : (
          <>
            <div className="flex flex-col gap-1">
              <span className="text-xs font-medium text-ink-2">{t("Réseau cible")}</span>
              <Segmented<Network>
                label={t("Réseau cible")}
                value={target}
                onChange={(v) => {
                  setTarget(v);
                  setError(null);
                }}
                options={[
                  { value: "instagram", label: t("Instagram"), disabled: countFor("instagram") === 0 },
                  { value: "facebook", label: t("Facebook Page"), disabled: countFor("facebook") === 0 },
                ]}
              />
            </div>

            {list.length > 1 ? (
              <label className="flex flex-col gap-1 text-xs text-ink-2">
                {t("Connecteur")}
                <select
                  aria-label={t("Connecteur")}
                  value={connectorId}
                  onChange={(e) => setConnectorId(e.target.value)}
                  className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink"
                >
                  {list.map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.label}
                    </option>
                  ))}
                </select>
              </label>
            ) : (
              <div className="text-sm text-ink-2">{t("Compte : {label}", { label: connector?.label ?? "" })}</div>
            )}

            <label className="flex flex-col gap-1 text-xs text-ink-2">
              <span className="flex items-center justify-between gap-2">
                <span>{t("Légende")}</span>
                <span className={tooLong ? "font-medium text-danger-ink" : "font-mono text-ink-3"}>
                  {target === "instagram" ? `${caption.length} / ${INSTAGRAM_MAX}` : caption.length}
                </span>
              </span>
              <textarea
                aria-label={t("Légende")}
                value={caption}
                onChange={(e) => {
                  setCaption(e.target.value);
                  setError(null);
                }}
                rows={4}
                placeholder={t("Écrire une légende…")}
                className="w-full resize-y rounded-[10px] border border-line-strong bg-surface px-3 py-2 text-sm text-ink focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
              />
            </label>
            {tooLong && (
              <p className="-mt-2 text-xs text-danger-ink" role="alert">
                {t("Légende Instagram trop longue : 2200 caractères maximum.")}
              </p>
            )}

            {target === "instagram" && (
              <div className="rounded-[12px] border border-line/60 bg-ink/[0.03] p-3 text-xs">
                <div className="flex items-center gap-2 font-medium text-ink">
                  <Globe className="size-4" />
                  {t("URL publique temporaire")}
                </div>
                <p className="mt-1 text-ink-2">
                  {t("Instagram exige une URL publique temporaire pour récupérer le média.")}
                </p>
                {!apiListening ? (
                  <div className="mt-2 flex flex-wrap items-center gap-2">
                    <span className="text-attention-ink">
                      {t("L'API locale est désactivée : activez-la pour publier sur Instagram.")}
                    </span>
                    <Button size="sm" variant="secondary" loading={activating} onClick={() => void enableApi()}>
                      {t("Activer l'API locale")}
                    </Button>
                  </div>
                ) : (
                  <p className="mt-2 text-ok-ink">
                    {t("API locale active (port {port}).", { port: api?.port ?? "" })}
                  </p>
                )}
                {!customUrl &&
                  (tailscaleBlocked ? (
                    <p className="mt-1 text-attention-ink">
                      {t("Le tunnel Tailscale n'est pas accessible depuis Internet par Meta : utilisez Cloudflare ou renseignez une URL publique de base.")}
                    </p>
                  ) : noTunnelTool ? (
                    <p className="mt-1 text-attention-ink">
                      {t("Aucun outil de tunnel (cloudflared/tailscale) détecté : renseignez une URL publique de base ou installez cloudflared.")}
                    </p>
                  ) : tunnel?.running && tunnel.url ? (
                    <p className="mt-1 break-all text-ink-3">
                      {t("Tunnel public actif")} : <code className="font-mono">{tunnel.url}</code>
                    </p>
                  ) : (
                    <p className="mt-1 text-ink-3">{t("Le tunnel public sera démarré automatiquement.")}</p>
                  ))}
                <label className="mt-2 flex flex-col gap-1 text-ink-2">
                  {t("URL publique de base (optionnelle)")}
                  <input
                    aria-label={t("URL publique de base (optionnelle)")}
                    value={publicBaseUrl}
                    onChange={(e) => {
                      setPublicBaseUrl(e.target.value);
                      setError(null);
                    }}
                    placeholder="https://mon-domaine.example"
                    className="h-8 rounded-[8px] border border-line-strong bg-surface px-2 text-xs text-ink"
                  />
                </label>
                <p className="mt-1 text-ink-3">{t("Laissez vide pour utiliser le tunnel public Wroom (cloudflared).")}</p>
                <p className="mt-2 text-ink-3">
                  {asset.kind === "video"
                    ? t("Format Instagram : la vidéo est publiée en Reels (MP4/MOV).")
                    : t("Format Instagram : l'image est convertie en JPEG si nécessaire.")}
                </p>
              </div>
            )}

            {error && (
              <p role="alert" className="rounded-[10px] border border-danger/40 bg-danger/10 px-3 py-2 text-sm text-danger-ink">
                {error}
              </p>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}
