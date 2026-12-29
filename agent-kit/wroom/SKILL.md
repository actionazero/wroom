---
name: wroom
description: Generate images and short videos, ask questions, give tasks to AI employees and control the desktop with Wroom, a local-first desktop app that runs on the user's own PC with their own AI providers (Ollama local, OpenRouter, DeepSeek, NVIDIA or any OpenAI-compatible API). Use when the user asks to create or edit an image or video, ask an AI a question, hand work to a Wroom employee by name, take a screenshot or drive the keyboard/pointer on Wayland (Computer Use), and the Wroom MCP server (tools wroom_status, wroom_generate, wroom_chat, wroom_get_job, wroom_list_jobs, wroom_cancel_job, wroom_list_employees, wroom_assign_task, wroom_computer_status, wroom_screenshot, wroom_cursor_move, wroom_click, wroom_type_text, wroom_press_key) or the Wroom REST API is available.
---

# Wroom

Wroom is a local-first desktop app: you (the agent) send a request through its local API (REST or MCP), Wroom runs it with the user's configured AI providers on their own computer, and you get the files or the answer back.

## Before the first request

1. Call `wroom_status`. It tells you the configured providers, whether generation is available, and how many jobs are unfinished.
2. If nothing is able to generate, stop and tell the user to open Wroom › Fournisseurs and configure Ollama or an API key.
3. If the MCP tools are missing, see `references/setup.md`.

## Make an image or a video

1. Write a clear prompt (subject, setting, light, style). Any language works; French and English are recommended.
2. Call `wroom_generate` with `kind` (`image` or `video`), `prompt` and a **unique `request_id`** (for example `img-2026-12-29-01`).
3. Poll with `wroom_get_job` until the job is `completed`, `failed` or `cancelled`. Images usually take 5–30 s; videos 20 s to a few minutes.
4. Give the user the output file path or prompt and use `wroom_list_jobs` to check status. Images are saved in the user's library folder (default `~/Pictures/Wroom`).

## Ask a question

Call `wroom_chat` with `prompt` and a unique `request_id`, then read the answer from `wroom_get_job` (`resultText`).

## Employees and tasks

- `wroom_list_employees` lists employees (name, handle, status).
- `wroom_assign_task` gives a task to an employee (by handle or name) with `prompt`, optional `title` and a unique `request_id`. The employee answers with its identity and memory files using the active chat provider.
- Wait for the task with `wroom_list_jobs` / `wroom_get_job` until it is completed.

## Computer Use (Wayland)

Computer Use lets you take screenshots and drive the keyboard and pointer on the user's Wayland desktop. It is **disabled by default** and only works with an API key that has the **staff** scope.

1. Call `wroom_computer_status` first. It reports whether Computer Use is enabled, whether the session is Wayland, and which screenshot/input backend is available. If disabled, ask the user to enable it in Wroom › Réglages › Computer Use.
2. Take a screenshot with `wroom_screenshot` (`path` optional, relative to the screenshots folder) and inspect the returned PNG path.
3. Use `wroom_cursor_move` (`x`, `y`), `wroom_click` (`button`: left/right/middle), `wroom_type_text` (`text`) and `wroom_press_key` (`key`: `enter`, `tab`, `ctrl+l`, `ctrl+shift+t`, `f5`, …).
4. With the default « ask » approval scope, every action waits for the user to allow it in the Wroom window (up to 120 s). Tell the user what you are about to do. Never loop actions blindly; check the result with a new screenshot.
5. X11 is not supported. Keep coordinates within the screen dimensions reported by the screenshot.

## Agent platform (tools, goals, workflows)

Wroom has a full local agent loop (tool calling on Ollama/OpenAI-compatible providers) with web, files, sandbox, browser, documents, connectors, MCP client and audit. Use `wroom_agent_run` (staff scope) to start a run with a goal, then poll `wroom_agent_status { run_id }` until `completed`, `failed` or `cancelled`. Sensitive tools wait for user approval in the Wroom window. Read `wroom_audit`, `wroom_goal_list` / `wroom_goal_add`, `wroom_workflow_list` / `wroom_workflow_run` to manage goals and automations. REST equivalents: `POST /v1/agent/runs`, `GET /v1/agent/runs/{id}`, `GET /v1/agent/tools`, `GET /v1/agent/audit`, `GET/POST /v1/goals`, `GET/POST /v1/workflows`, `POST /v1/workflows/{id}/run`, `POST /v1/hooks/{secret}`.

## REST API

- Base: `http://127.0.0.1:47821/v1` · MCP: `http://127.0.0.1:47821/mcp`
- Auth: `Authorization: Bearer wsk_…` (create a key in Wroom › Réglages › API & agent).
- Endpoints: `GET /v1/status`, `GET/POST /v1/jobs`, `GET /v1/jobs/{id}`, `POST /v1/jobs/{id}/cancel`, `POST /v1/chat`, `GET /v1/employees`, `GET/POST /v1/tasks`, `GET /v1/computer/status`, `POST /v1/computer/tool` (`{ "tool": "screenshot", "arguments": {} }`, staff scope).
