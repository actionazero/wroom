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
