import type {
  AddMemoryInput,
  Checkpoint,
  CheckpointInput,
  Entity,
  GraphSnapshot,
  Memory,
  ScoredMemory,
  Telemetry,
} from "./types";

const TOKEN_KEY = "hermes-memory-token";

export class AuthError extends Error {
  constructor() {
    super("unauthorized");
    this.name = "AuthError";
  }
}

export function getToken(): string | null {
  try {
    return localStorage.getItem(TOKEN_KEY);
  } catch {
    return null;
  }
}

/** SSE URL for the Live Neural Pulse stream. EventSource cannot
 * set headers, so the Bearer token rides as a query parameter
 * (server checks it constant-time, never logs it). */
export function eventsUrl(): string {
  const token = getToken();
  return token ? `/api/events?token=${encodeURIComponent(token)}` : "/api/events";
}

export function setToken(token: string | null) {
  try {
    if (token) localStorage.setItem(TOKEN_KEY, token);
    else localStorage.removeItem(TOKEN_KEY);
  } catch {
    /* storage unavailable; token lives for this page load only */
  }
}

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers);
  const token = getToken();
  if (token) headers.set("Authorization", `Bearer ${token}`);
  if (init.body) headers.set("Content-Type", "application/json");
  const resp = await fetch(path, { ...init, headers });
  if (resp.status === 401) throw new AuthError();
  const data = (await resp.json().catch(() => null)) as
    | (T & { error?: string })
    | null;
  if (!resp.ok) {
    throw new Error(data?.error ?? `HTTP ${resp.status}`);
  }
  return data as T;
}

const qs = (params: Record<string, string | number | undefined>) => {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined && value !== "") search.set(key, String(value));
  }
  const text = search.toString();
  return text ? `?${text}` : "";
};

export const api = {
  telemetry: () => request<Telemetry>("/api/telemetry"),

  graph: (namespace?: string, channel?: string) =>
    request<GraphSnapshot>(`/api/graph${qs({ namespace, channel })}`),

  listMemories: (namespace?: string, channel?: string, limit = 50) =>
    request<{ memories: Memory[] }>(
      `/api/memories${qs({ namespace, channel, limit })}`,
    ),

  addMemory: (input: AddMemoryInput) =>
    request<{ memory: Memory; deduplicated: boolean; merged: boolean }>(
      "/api/memories",
      { method: "POST", body: JSON.stringify(input) },
    ),

  getMemory: (id: number) =>
    request<{ memory: Memory; entities: Entity[] }>(`/api/memories/${id}`),

  updateMemory: (
    id: number,
    patch: {
      content?: string;
      summary?: string;
      importance?: number;
      tags?: string[];
    },
  ) =>
    request<{ memory: Memory; entities: Entity[] }>(`/api/memories/${id}`, {
      method: "PUT",
      body: JSON.stringify(patch),
    }),

  deleteMemory: (id: number) =>
    request<{ deleted: number }>(`/api/memories/${id}`, { method: "DELETE" }),

  search: (query: string, namespace?: string, channel?: string, limit = 20) =>
    request<{ results: ScoredMemory[] }>("/api/search", {
      method: "POST",
      body: JSON.stringify({ query, namespace, channel, limit }),
    }),

  checkpoints: (limit = 10) =>
    request<{ checkpoints: Checkpoint[] }>(`/api/checkpoints${qs({ limit })}`),

  addCheckpoint: (input: CheckpointInput) =>
    request<{ checkpoint: Checkpoint }>("/api/checkpoints", {
      method: "POST",
      body: JSON.stringify(input),
    }),

  entityMemories: (id: number) =>
    request<{ memories: Memory[] }>(`/api/entities/${id}/memories`),

  updateEntity: (
    id: number,
    patch: {
      namespace?: string;
      name?: string;
      type?: string;
      description?: string;
    },
  ) =>
    request<{ entity: Entity }>(`/api/entities/${id}`, {
      method: "PUT",
      body: JSON.stringify(patch),
    }),

  deleteEntity: (id: number) =>
    request<{ deleted: number }>(`/api/entities/${id}`, { method: "DELETE" }),
};
