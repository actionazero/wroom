# Wroom MCP tools

- `wroom_status` — providers, availability, unfinished jobs, employees.
- `wroom_generate` — `{ prompt, kind: "image"|"video", request_id?, account? }`.
- `wroom_chat` — `{ prompt, request_id? }`.
- `wroom_get_job` — `{ job_id }`.
- `wroom_list_jobs` — `{ limit? }`.
- `wroom_cancel_job` — `{ job_id }`.
- `wroom_list_employees` — list employees.
- `wroom_assign_task` — `{ employee, prompt, title?, request_id? }`.
