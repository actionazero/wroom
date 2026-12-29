# Wroom MCP tools

- `wroom_status` — providers, availability, unfinished jobs, employees.
- `wroom_generate` — `{ prompt, kind: "image"|"video", request_id?, account? }`.
- `wroom_chat` — `{ prompt, request_id? }`.
- `wroom_get_job` — `{ job_id }`.
- `wroom_list_jobs` — `{ limit? }`.
- `wroom_cancel_job` — `{ job_id }`.
- `wroom_list_employees` — list employees.
- `wroom_assign_task` — `{ employee, prompt, title?, request_id? }`.
- `wroom_computer_status` — Computer Use availability (Wayland, backends, settings).
- `wroom_screenshot` — `{ path? }` — capture the screen to a PNG in Wroom's screenshots folder.
- `wroom_cursor_move` — `{ x, y }` — move the pointer to absolute coordinates.
- `wroom_click` — `{ button?: "left"|"right"|"middle" }`.
- `wroom_type_text` — `{ text }`.
- `wroom_press_key` — `{ key }` (e.g. `enter`, `ctrl+l`, `ctrl+shift+t`, `f5`).

Computer Use tools are disabled by default (Wroom › Réglages › Computer Use), require a `staff` scope API key, and wait for user approval in the Wroom window unless the scope is « always allow ».
- `wroom_agent_run` — `{ prompt, session_id?, employee_id? }` (staff scope) — start an agent run with tools.
- `wroom_agent_status` — `{ run_id? }` — read one run with messages, or list recent runs.
- `wroom_agent_cancel` — `{ run_id }` (staff) — cancel a running agent run.
- `wroom_audit` — `{ limit? }` — read the audit log.
- `wroom_goal_list`, `wroom_goal_add` — goals.
- `wroom_workflow_list`, `wroom_workflow_run` — automations.

## Agent REST endpoints
- `POST /v1/agent/runs` (`{ prompt, session_id?, employee_id?, provider_id? }`, staff)
- `GET /v1/agent/runs`, `GET /v1/agent/runs/{id}`, `GET /v1/agent/tools`, `GET /v1/agent/audit`
- `GET/POST /v1/goals`, `GET/POST /v1/workflows`, `POST /v1/workflows/{id}/run`
- `POST /v1/hooks/{secret}` (`{ prompt }` or `{ workflow_id }`)

- `POST /v1/agent/runs/{id}/cancel`, `GET/DELETE /v1/agent/sessions[/{id}]`, `DELETE /v1/goals/{id}`, `DELETE /v1/workflows/{id}`
- `POST /v1/hooks/{secret}` supports optional `X-Wroom-Signature: sha256=<hmac-sha256-hex>` header.

- Mobile PWA: `GET /app` (installable web chat, staff API key).
- WhatsApp Cloud webhook: `GET/POST /v1/connectors/whatsapp/webhook`.
- Instagram tools (when connector configured): `instagram_profile`, `instagram_list_media`, `instagram_publish_image`.
- Email: `email_send` supports workspace `attachments`; `email_read` supports `save_attachments`; `email_list` supports `query`.

- VM SSH (connecteur `vm`): `vm_status`, `vm_exec`, `vm_upload`, `vm_download`.
- Calendar: `calendar_upcoming`, `calendar_add_event`, `calendar_delete_event` (local, ICS, CalDAV, Google OAuth2).
- Browser: `browser_scroll`, `browser_wait`, `browser_select`, `browser_new_tab`.
- Workflow triggers: `email` (unread mail) and `calendar` (upcoming events).

- Spaces (interactive HTML artifacts): `space_list`, `space_get`, `space_create`, `space_update`.
- Ideas: `idea_list`, `idea_add`.
- Extended connectors: `meta_ads_insights`, `meta_ads_campaigns`, `facebook_page_info`, `facebook_page_post`, `hubspot_contacts_search`, `hubspot_deals_list`, `hubspot_create_contact`, `xero_invoices_list`, `xero_contacts_list`. Microsoft 365/Outlook uses the email/calendar tools with Microsoft OAuth2 (Graph).
