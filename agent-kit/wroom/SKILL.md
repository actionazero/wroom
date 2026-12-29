---
name: wroom
description: Generate images and short videos, ask questions and give tasks to AI employees with Wroom, a local-first desktop app that runs on the user's own PC with their own AI providers (Ollama local, OpenRouter, DeepSeek, NVIDIA or any OpenAI-compatible API). Use when the user asks to create or edit an image or video, ask an AI a question, or hand work to a Wroom employee by name, and the Wroom MCP server (tools wroom_status, wroom_generate, wroom_chat, wroom_get_job, wroom_list_jobs, wroom_cancel_job, wroom_list_employees, wroom_assign_task) or the Wroom REST API is available.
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

## REST API

- Base: `http://127.0.0.1:47821/v1` · MCP: `http://127.0.0.1:47821/mcp`
- Auth: `Authorization: Bearer wsk_…` (create a key in Wroom › Réglages › API & agent).
- Endpoints: `GET /v1/status`, `GET/POST /v1/jobs`, `GET /v1/jobs/{id}`, `POST /v1/jobs/{id}/cancel`, `POST /v1/chat`, `GET /v1/employees`, `GET/POST /v1/tasks`.
