# Workflows

- Image: `wroom_generate` with `kind: "image"`, wait via `wroom_get_job`.
- Video: `wroom_generate` with `kind: "video"` (OpenRouter video model needed), wait 20 s–several minutes.
- Question: `wroom_chat`, then read `resultText`.
- Delegation: `wroom_assign_task` to an employee handle, then follow the task/job.
