-- P3 主链第二、三段：作业/答卷交换包映射与 grade.updated 回流 outbox。
CREATE TABLE IF NOT EXISTS exchange_package (
  package_id  TEXT PRIMARY KEY,
  exam_id     BIGINT NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
  school_id   TEXT NOT NULL,
  class_id    TEXT NOT NULL,
  subject_id  TEXT NOT NULL,
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- 题号 → examgen 稳定 ID 引用（仅带 examgen 引用的题参与题库质量分回写）
ALTER TABLE exam_answers ADD COLUMN IF NOT EXISTS item_id TEXT;

-- 与 admin / examgen 一致的 outbox 形态：存契约 EventEnvelope 的序列化 JSON。
CREATE TABLE IF NOT EXISTS event_outbox (
  event_id     TEXT PRIMARY KEY,
  school_id    TEXT NOT NULL,
  topic        TEXT NOT NULL,
  payload_json JSONB NOT NULL,
  occurred_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
  delivered_at TIMESTAMPTZ
);
CREATE INDEX IF NOT EXISTS idx_qm_outbox_pending
  ON event_outbox(school_id, delivered_at, occurred_at);
