import { invoke } from "@tauri-apps/api/core";

export interface Template {
  id: number;
  name: string;
  version: number;
  definition: Record<string, unknown>;
  base_image_path: string;
  created_at: string;
}

interface Envelope<T> {
  code: number;
  data: T;
  message: string;
}

/** M0 验收链路：Vue -> invoke -> Rust command -> 内网 API -> PG -> 一行模板数据 */
export async function fetchTemplates(): Promise<Template[]> {
  const res = await invoke<Envelope<Template[]>>("fetch_templates");
  if (res.code !== 0) throw new Error(res.message || `错误码 ${res.code}`);
  return res.data;
}
