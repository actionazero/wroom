# Connect an agent to Wroom

1. Open Wroom › Réglages › API & agent, enable the API and create an API key (`wsk_…`).
2. REST agents: `http://127.0.0.1:47821/v1` with `Authorization: Bearer <key>`.
3. MCP agents: `http://127.0.0.1:47821/mcp` (JSON-RPC, `initialize` / `tools/list` / `tools/call`).
4. Check the connection with `GET /v1/status` or the `wroom_status` tool.
5. Computer Use (optional, Wayland only): enable it in Wroom › Réglages › Computer Use and use a key with the `staff` scope. Install `grim` + `wtype` + `wlrctl` (Hyprland/wlroots) or `spectacle` + `ydotool` (KDE Plasma). See `docs/COMPUTER_USE.md`.

## Agent tools (optional)

- Sandbox shell/Python: `bubblewrap`; browser: `chromium`; OCR: `tesseract`; voice: `whisper-cpp` (ggml-base model) + `espeak-ng`; e-mail connector: `python3`.
- Configure connectors and MCP servers in Wroom › Connecteurs. Tool policies (allow/ask/deny) are in Connecteurs › Outils & skills.
- REST/MCP agent runs require a `staff` scope API key.
