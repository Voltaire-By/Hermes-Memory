export interface Memory {
  id: number;
  user_id: string;
  namespace: string;
  content: string;
  summary: string | null;
  importance: number;
  content_hash: string;
  channel: string | null;
  session_id: string | null;
  model: string | null;
  source: string | null;
  metadata: unknown;
  tags: string[];
  superseded_by: number | null;
  created_at: number;
  updated_at: number;
  last_accessed_at: number | null;
  access_count: number;
}

export interface Entity {
  id: number;
  user_id: string;
  namespace: string;
  name: string;
  type: string;
  description: string | null;
  created_at: number;
}

export interface GraphNode extends Entity {
  memory_count: number;
  memory_ids: number[];
  channels: string[];
}

export interface Relation {
  id: number;
  source_entity: number;
  target_entity: number;
  relation_type: string;
  memory_id: number | null;
  weight: number;
  created_at: number;
}

export interface GraphSnapshot {
  nodes: GraphNode[];
  relations: Relation[];
  memories: Memory[];
}

export interface Checkpoint {
  id: number;
  user_id: string;
  namespace: string;
  topic: string;
  summary: string;
  progress: string | null;
  context: unknown;
  next_action: string | null;
  channel: string | null;
  session_id: string | null;
  model: string | null;
  created_at: number;
}

export interface ScoreBreakdown {
  vector: number | null;
  keyword: number | null;
  graph: number | null;
  temporal: number;
  importance: number;
  total: number;
}

export interface ScoredMemory {
  memory: Memory;
  score: ScoreBreakdown;
}

export interface Telemetry {
  memories: number;
  entities: number;
  relations: number;
  checkpoints: number;
  namespaces: { namespace: string; memories: number; entities: number }[];
  channels: { channel: string; memories: number }[];
  last_channel: string | null;
  last_model: string | null;
  last_activity_at: number | null;
  version: string;
  uptime_secs: number;
  embedding: { mode: "api" | "fts5-graph"; provider: string; dimension: number };
}

export interface AddMemoryInput {
  content: string;
  namespace: string;
  summary?: string;
  importance?: number;
  tags?: string[];
  entities?: { name: string; type?: string; description?: string }[];
  relations?: { source: string; target: string; relation_type: string }[];
}

export interface CheckpointInput {
  topic: string;
  summary: string;
  namespace?: string;
  progress?: string;
  context?: unknown;
  next_action?: string;
}

/** Live Neural Pulse activity event from GET /api/events (SSE). */
export interface ActivityEvent {
  activity: "recall" | "write" | "checkpoint";
  tool: string;
  channel: string | null;
  session_id: string | null;
  model: string | null;
  namespace: string | null;
  entity_ids: number[];
  memory_ids: number[];
  relation_ids: number[];
  timestamp: number;
}
