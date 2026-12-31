import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { PublishDialog } from "../src/renderer/screens/PublishDialog";
import { setState } from "../src/renderer/lib/store";
import type { Asset } from "@shared/types";

const asset: Asset = {
  id: "ast_pub",
  jobId: "job_1",
  batchId: null,
  path: "/home/test/Pictures/Wroom/2026/12/photo.png",
  sha256: "sha-pub",
  kind: "image",
  mime: "image/png",
  width: 1024,
  height: 1024,
  durationMs: null,
  filename: "photo.png",
  bytes: 2048,
  favorite: false,
  trashedAt: null,
  missing: false,
  accountAlias: null,
  prompt: "Coucher de soleil sur la mer",
  site: "muse",
  parentAssetId: null,
  chainId: null,
  stepIndex: null,
  sourceStatus: null,
  sourceOwnerId: null,
  sourceVia: null,
  tags: [],
  collectionId: null,
  createdAt: 1,
  rev: 1,
};

const connectors = [
  { id: "con_ig", kind: "instagram", label: "IG @wroomia", config: { igUserId: "1784" }, enabled: true, secretsSet: ["token"] },
  { id: "con_fb", kind: "facebook", label: "Page Wroom Studio", config: { pageId: "1576" }, enabled: true, secretsSet: ["token"] },
];

function mockBridge(overrides: Record<string, (input: Record<string, unknown>) => unknown> = {}) {
  const invoke = vi.fn(async (command: string, input: Record<string, unknown>) => {
    if (command in overrides) return { ok: true, data: overrides[command](input) };
    if (command === "connector.list") return { ok: true, data: { items: connectors } };
    if (command === "api.status") return { ok: true, data: { enabled: true, listening: true, port: 47821 } };
    if (command === "tunnel.status") return { ok: true, data: { running: false, url: "", kind: "", hasCloudflared: true, hasTailscale: false } };
    if (command === "library.publish") {
      const target = String(input.target);
      return {
        ok: true,
        data: {
          published: true,
          network: target,
          connectorId: input.connectorId,
          connectorLabel: target === "instagram" ? "IG @wroomia" : "Page Wroom Studio",
          mediaId: target === "instagram" ? "ig_media_123" : "fb_media_1",
          postId: target === "facebook" ? "1576_fb_post" : null,
          permalink: target === "facebook" ? "https://www.facebook.com/1576_fb_post" : null,
        },
      };
    }
    return { ok: true, data: {} };
  });
  (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
  return invoke;
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null });
});

describe("PublishDialog 0.45", () => {
  it("publishes an image to Instagram with the edited caption and shows success", async () => {
    const invoke = mockBridge();
    const onClose = vi.fn();
    render(<PublishDialog asset={asset} onClose={onClose} />);
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    expect(await screen.findByText("Compte : IG @wroomia")).toBeInTheDocument();
    const caption = screen.getByLabelText("Légende");
    expect(caption).toHaveValue("Coucher de soleil sur la mer");
    fireEvent.change(caption, { target: { value: "Nouvelle légende #wroom" } });
    fireEvent.click(screen.getByRole("button", { name: "Publier" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("library.publish", {
        assetId: "ast_pub",
        target: "instagram",
        connectorId: "con_ig",
        caption: "Nouvelle légende #wroom",
      }),
    );
    expect(await screen.findByText("Publié sur Instagram")).toBeInTheDocument();
    expect(screen.getByText("Identifiant du média : ig_media_123")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Publier à nouveau" }));
    expect(await screen.findByRole("button", { name: "Publier" })).toBeInTheDocument();
  });

  it("asks to enable the local API before publishing to Instagram", async () => {
    let enabled = false;
    const invoke = mockBridge({
      "api.status": () => ({ enabled, listening: enabled, port: 47821 }),
      "api.setEnabled": (input) => {
        enabled = !!input.enabled;
        return { enabled, listening: enabled, port: 47821 };
      },
    });
    render(<PublishDialog asset={asset} onClose={vi.fn()} />);
    expect(await screen.findByText("L'API locale est désactivée : activez-la pour publier sur Instagram.")).toBeInTheDocument();
    const publish = screen.getByRole("button", { name: "Publier" });
    expect(publish).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Activer l'API locale" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("api.setEnabled", { enabled: true }));
    expect(await screen.findByText("API locale active (port 47821).")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Publier" })).toBeEnabled();
  });

  it("publishes to a Facebook Page (single connector auto-selected) and opens the post", async () => {
    const invoke = vi.fn(async (command: string, input: Record<string, unknown>) => {
      if (command === "connector.list") return { ok: true, data: { items: [connectors[1]] } };
      if (command === "api.status") return { ok: true, data: { enabled: false, listening: false, port: 47821 } };
      if (command === "tunnel.status") return { ok: true, data: { running: false, hasCloudflared: false, hasTailscale: false } };
      if (command === "library.publish") {
        return {
          ok: true,
          data: {
            published: true,
            network: "facebook",
            connectorId: input.connectorId,
            connectorLabel: "Page Wroom Studio",
            mediaId: "fb_media_1",
            postId: "1576_fb_post",
            permalink: "https://www.facebook.com/1576_fb_post",
          },
        };
      }
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    render(<PublishDialog asset={asset} onClose={vi.fn()} />);
    expect(await screen.findByText("Compte : Page Wroom Studio")).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Page Facebook" })).toHaveAttribute("aria-checked", "true");
    fireEvent.click(screen.getByRole("button", { name: "Publier" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("library.publish", {
        assetId: "ast_pub",
        target: "facebook",
        connectorId: "con_fb",
        caption: "Coucher de soleil sur la mer",
      }),
    );
    expect(await screen.findByText("Publié sur Facebook")).toBeInTheDocument();
    expect(screen.getByText("Identifiant de publication : 1576_fb_post")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Ouvrir la publication" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("app.openUrl", { url: "https://www.facebook.com/1576_fb_post" }),
    );
  });

  it("guides to Connectors when no publication connector is enabled", async () => {
    mockBridge({ "connector.list": () => ({ items: [] }) });
    render(<PublishDialog asset={asset} onClose={vi.fn()} />);
    expect(
      await screen.findByText("Aucun connecteur Instagram ou Facebook activé. Configurez-en un dans Connecteurs."),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Ouvrir Connecteurs" })).toBeInTheDocument();
  });

  it("blocks Instagram captions over 2200 characters", async () => {
    mockBridge();
    render(<PublishDialog asset={asset} onClose={vi.fn()} />);
    const caption = await screen.findByLabelText("Légende");
    fireEvent.change(caption, { target: { value: "x".repeat(2201) } });
    expect(await screen.findByText("Légende Instagram trop longue : 2200 caractères maximum.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Publier" })).toBeDisabled();
    fireEvent.click(screen.getByRole("radio", { name: "Page Facebook" }));
    expect(screen.queryByText("Légende Instagram trop longue : 2200 caractères maximum.")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Publier" })).toBeEnabled();
  });
});
