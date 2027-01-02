-- M3/§6.2：长任务（配准/发布）进度表，配合 GET /api/tasks/:id 查询
CREATE TABLE IF NOT EXISTS tasks (
  id         TEXT PRIMARY KEY,
  exam_id    BIGINT REFERENCES exams(id) ON DELETE CASCADE,
  kind       TEXT NOT NULL,                 -- align / publish
  status     TEXT NOT NULL DEFAULT 'running', -- running / done / failed
  total      INT NOT NULL DEFAULT 0,
  done       INT NOT NULL DEFAULT 0,
  message    TEXT,
  result     JSONB,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
