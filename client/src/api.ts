import { invoke } from "@tauri-apps/api/core";

export interface Template {
  id: number;
  name: string;
  version: number;
  definition: Record<string, unknown>;
  base_image_path: string;
  created_at: string;
}

export interface CreateTemplatePayload {
  name: string;
  definition: Record<string, unknown>;
  base_image_path: string;
}

export interface UpdateTemplatePayload extends CreateTemplatePayload {}

export interface DeriveTemplatePayload {
  name?: string;
  definition?: Record<string, unknown>;
  base_image_path?: string;
}

interface Envelope<T> {
  code: number;
  data: T;
  message: string;
}

async function unwrap<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const res = await invoke<Envelope<T>>(command, args);
  if (res.code !== 0) throw new Error(res.message || `错误码 ${res.code}`);
  return res.data;
}

/** Vue -> invoke -> Rust command -> 内网 API -> PG */
export function fetchTemplates(): Promise<Template[]> {
  return unwrap<Template[]>("fetch_templates");
}

export function fetchTemplate(id: number): Promise<Template> {
  return unwrap<Template>("fetch_template", { id });
}

export function fetchTemplateVersions(id: number): Promise<Template[]> {
  return unwrap<Template[]>("fetch_template_versions", { id });
}

export function createTemplate(payload: CreateTemplatePayload): Promise<Template> {
  return unwrap<Template>("create_template", { payload });
}

export function updateTemplate(id: number, payload: UpdateTemplatePayload): Promise<Template> {
  return unwrap<Template>("update_template", { id, payload });
}

export function deriveTemplate(id: number, payload: DeriveTemplatePayload): Promise<Template> {
  return unwrap<Template>("derive_template", { id, payload });
}

export interface Corner {
  x: number;
  y: number;
}

export interface SheetResult {
  image_path: string;
  align_status: string;
  corners: Corner[];
  blocks: Array<{
    block_type: string;
    question_no: number | null;
    bbox: { x: number; y: number; w: number; h: number };
  }>;
  error: string | null;
  sheet_id: number | null;
}

export interface AlignSummary {
  total: number;
  ok: number;
  fallback: number;
  failed: number;
  sheets: SheetResult[];
}

export function alignScans(payload: {
  template_id: number;
  image_paths: string[];
  corner_prior?: Corner[] | null;
}): Promise<AlignSummary> {
  return unwrap<AlignSummary>("align_scans", payload);
}
