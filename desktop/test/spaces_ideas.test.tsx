import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import { Spaces } from "../src/renderer/screens/Spaces";
import { Ideas } from "../src/renderer/screens/Ideas";
import { setState } from "../src/renderer/lib/store";

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null });
  const invoke = vi.fn(async (command: string) => {
    if (command === "space.list") return { ok: true, data: { items: [] } };
    if (command === "idea.list") return { ok: true, data: { items: [] } };
    return { ok: true, data: {} };
  });
  (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
});

describe("Spaces and Ideas screens", () => {
  it("opens the new interactive space dialog", async () => {
    render(<Spaces />);
    expect(await screen.findByText(/Aucun espace pour l'instant/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Créer un espace" }));
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    expect(screen.getByText("Nouvel espace interactif")).toBeInTheDocument();
    expect(screen.getByLabelText("HTML / CSS / JS (exécuté dans un cadre isolé ; état persistant via window.wroomSpace.save(objet))")).toBeInTheDocument();
  });

  it("opens the new idea dialog", async () => {
    render(<Ideas />);
    expect(await screen.findByText(/Aucune idée pour l'instant/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Nouvelle idée" }));
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    expect(screen.getByLabelText("Titre")).toBeInTheDocument();
  });
});
