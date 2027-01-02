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
  exam_id?: number | null;
}): Promise<AlignSummary> {
  return unwrap<AlignSummary>("align_scans", payload);
}

// ── M3 阅卷 ────────────────────────────────────────────────

export interface Exam {
  id: number;
  name: string;
  subject: string;
  template_id: number;
  template_version: number;
  status: string;
}

export interface UncertainItem {
  sheet_id: number;
  question_no: number;
  detected: string | null;
  image_path: string | null;
}

export interface MarkingSlice {
  sheet_id: number;
  question_no: number;
  full_score: number;
  image_path: string;
  existing_score: number | null;
  existing_comment: string | null;
  student_no: string | null;
  student_name: string | null;
  class_id: string | null;
  marked_count: number;
  total_count: number;
}

export interface MarkingProgressItem {
  sheet_id: number;
  student_no: string | null;
  student_name: string | null;
  question_no: number;
  image_path: string;
  score: number | null;
  comment: string | null;
  marked: boolean;
}

export interface TaskInfo {
  task_id: string;
  kind: string;
  status: "running" | "done" | "failed";
  total: number;
  done: number;
  message: string | null;
  result: AlignSummary | null;
}

export function listExams(): Promise<Exam[]> {
  return unwrap<Exam[]>("list_exams");
}

export function createExam(payload: {
  name: string;
  subject: string;
  template_id: number;
  template_version: number;
}): Promise<Exam> {
  return unwrap<Exam>("create_exam", payload);
}

export function putAnswers(
  id: number,
  answers: Array<{ question_no: number; q_type: string; answer?: string; full_score: number }>,
): Promise<unknown> {
  return unwrap("put_answers", { id, payload: { answers } });
}

export function recognizeExam(id: number): Promise<{ recognized: number; uncertain: number }> {
  return unwrap("recognize_exam", { id });
}

export function uncertainQueue(id: number): Promise<UncertainItem[]> {
  return unwrap<UncertainItem[]>("uncertain_queue", { id });
}

export function reviewObjective(items: Array<{ sheet_id: number; question_no: number; answer: string }>): Promise<unknown> {
  return unwrap("review_objective", { payload: { items } });
}

export function markingNext(id: number): Promise<MarkingSlice | null> {
  return unwrap<MarkingSlice | null>("marking_next", { id });
}

export function submitSubjective(scores: Array<{ sheet_id: number; question_no: number; score: number; comment?: string }>): Promise<unknown> {
  return unwrap("submit_subjective", { payload: { scores } });
}

export function finalizeExam(id: number): Promise<unknown> {
  return unwrap("finalize_exam", { id });
}

// ── M4 统计与发布 ────────────────────────────────────────────

export interface Statistics {
  exam_id: number;
  student_count: number;
  class_avg: number;
  max_total: number;
  min_total: number;
  distribution: Array<{ bucket: string; count: number }>;
  questions: Array<{ question_no: number; avg: number; full_score: number; rate: number }>;
  students: Array<{ student_id: number; student_no: string; name: string; total: number; class_rank: number; percentile: number }>;
}

export function importRoster(students: Array<{ student_no: string; name: string; class_id: string }>): Promise<unknown> {
  return unwrap("import_roster", { payload: { students } });
}

export function listStudents(): Promise<Array<{ id: number; student_no: string; name: string; class_id: string; active: boolean }>> {
  return unwrap("list_students");
}

export function listSheets(id: number): Promise<Array<{ id: number; student_id: number | null; student_no: string | null; student_name: string | null; align_status: string; total_score: number }>> {
  return unwrap("list_sheets", { id });
}

export function bindSheets(id: number, bindings: Array<{ sheet_id: number; student_no: string }>): Promise<unknown> {
  return unwrap("bind_sheets", { id, payload: { bindings } });
}

export function examStatistics(id: number): Promise<Statistics> {
  return unwrap("exam_statistics", { id });
}

export function publishPackage(id: number, queryCode: string): Promise<{ package_id: number; file_name: string; file_path: string; sha256: string; student_count: number; size_bytes: number }> {
  return unwrap("publish_package", { id, payload: { query_code: queryCode } });
}

export function listPackages(id: number): Promise<Array<{ id: number; file_name: string; sha256: string; created_at: string }>> {
  return unwrap("list_packages", { id });
}

// ── M5 双屏 ────────────────────────────────────────────────

export function openStatsWindow(): Promise<void> {
  return invoke("open_stats_window");
}

export function pushStats(stats: Statistics): Promise<void> {
  return invoke("push_stats", { stats });
}

// ── P3 作业/答卷交换包（跨产品主链）──────────────────────────

export function ingestExchangePackage(packageJson: Record<string, unknown>): Promise<Record<string, unknown>> {
  return unwrap("ingest_exchange_package", { package: packageJson });
}

export function getExchangeResult(packageId: string): Promise<Record<string, unknown>> {
  return unwrap("get_exchange_result", { packageId });
}

export function finalizeExchangePackage(packageId: string): Promise<Record<string, unknown>> {
  return unwrap("finalize_exchange_package", { packageId });
}

export function listExchangeOutbox(): Promise<Array<Record<string, unknown>>> {
  return unwrap("list_exchange_outbox");
}

export function ackExchangeOutbox(eventId: string): Promise<unknown> {
  return unwrap("ack_exchange_outbox", { eventId });
}

// ── 原生对话框（文档 §7.1）──────────────────────────────────

/** 原生选择扫描图目录；取消返回 null */
export function pickScanFolder(): Promise<string | null> {
  return invoke<string | null>("pick_scan_folder");
}

/** 原生选择答题卡基准图；取消返回 null */
export function pickTemplateImage(): Promise<string | null> {
  return invoke<string | null>("pick_template_image");
}

/** 列出目录中的扫描图（按文件名排序） */
export function listImagesInFolder(folder: string): Promise<string[]> {
  return invoke<string[]>("list_images_in_folder", { folder });
}

/** 原生保存查询包到指定位置并打开所在目录；取消返回 null */
export function exportQueryPackage(sourcePath: string, defaultName: string): Promise<string | null> {
  return invoke<string | null>("export_query_package", { sourcePath, defaultName });
}

/** 原生选择 CSV / 文本名册文件；取消返回 null */
export function pickRosterFile(): Promise<string | null> {
  return invoke<string | null>("pick_roster_file");
}

/** 读取文本文件内容（UTF-8） */
export function readTextFile(path: string): Promise<string> {
  return invoke<string>("read_text_file", { path });
}

// ── 标准答案与自动绑定 ───────────────────────────────────────

export interface AnswerItemOut {
  question_no: number;
  q_type: string;
  answer: string | null;
  full_score: number;
}

export function getExamAnswers(examId: number): Promise<AnswerItemOut[]> {
  return unwrap<AnswerItemOut[]>("get_exam_answers", { id: examId });
}

export function autoBindSheets(examId: number): Promise<{ bound: number; unmatched: number; unmatched_sheet_ids: number[] }> {
  return unwrap("auto_bind_sheets", { id: examId });
}

// ── 第 4 步：回看/改分/打回、任务进度、考试状态 ─────────────

export function markingProgress(examId: number): Promise<MarkingProgressItem[]> {
  return unwrap("marking_progress", { id: examId });
}

export function markingSlice(examId: number, sheetId: number, questionNo: number): Promise<MarkingSlice | null> {
  return unwrap("marking_slice", { id: examId, sheetId, questionNo });
}

export function resetSubjective(sheetId: number, questionNo: number): Promise<unknown> {
  return invoke("reset_subjective", { sheetId, questionNo });
}

export function alignScansAsync(payload: {
  template_id: number;
  image_paths: string[];
  corner_prior?: Corner[] | null;
  exam_id?: number | null;
}): Promise<{ task_id: string; total: number }> {
  return unwrap("align_scans_async", payload);
}

export function getTask(taskId: string): Promise<TaskInfo> {
  return unwrap("get_task", { taskId });
}

export function changeExamStatus(examId: number, status: string): Promise<unknown> {
  return unwrap("change_exam_status", { id: examId, status });
}

export interface AuthStatus {
  authenticated: boolean;
  mode: string;
  message: string;
}

/** 登录：本机口令模式仅传 password，统一身份模式传 username + password */
export function login(payload: { username?: string; password: string }): Promise<AuthStatus> {
  return unwrap<AuthStatus>("login", payload);
}

export function logout(): Promise<AuthStatus> {
  return unwrap<AuthStatus>("logout");
}

export function authStatus(): Promise<AuthStatus> {
  return unwrap<AuthStatus>("auth_status");
}
