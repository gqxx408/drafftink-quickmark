-- 线上阅卷系统 初始建表（技术文档 §5.2）
-- 注意：原文 DDL 中 exams 引用了后置创建的 templates，此处按依赖顺序调整。

CREATE TABLE teachers (
  id            BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  username      TEXT NOT NULL UNIQUE,
  password_hash TEXT NOT NULL,
  display_name  TEXT NOT NULL,
  created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE students (
  id         BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  student_no TEXT NOT NULL UNIQUE,          -- 学号，查询包凭证之一
  name       TEXT NOT NULL,
  class_id   TEXT NOT NULL,
  active     BOOLEAN NOT NULL DEFAULT TRUE
);
CREATE INDEX idx_students_class ON students (class_id);

-- 先建 templates：exams.template_id 外键依赖它
CREATE TABLE templates (
  id              BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  name            TEXT NOT NULL,
  version         INT NOT NULL DEFAULT 1,
  definition      JSONB NOT NULL,           -- §4.1.1 的完整结构
  base_image_path TEXT NOT NULL,
  created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (name, version)
);
CREATE INDEX idx_templates_definition ON templates USING GIN (definition);

CREATE TABLE exams (
  id               BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  name             TEXT NOT NULL,
  subject          TEXT NOT NULL,
  template_id      BIGINT NOT NULL REFERENCES templates(id),
  template_version INT NOT NULL,
  held_at          DATE,
  status           TEXT NOT NULL DEFAULT 'draft',  -- draft/scanning/marking/published
  created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_exams_status ON exams (status);

CREATE TABLE exam_answers (
  exam_id    BIGINT NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
  question_no INT NOT NULL,
  q_type     TEXT NOT NULL,                 -- objective/subjective
  answer     TEXT,                          -- 客观题标准答案
  full_score NUMERIC(6,2) NOT NULL,
  PRIMARY KEY (exam_id, question_no)
);

CREATE TABLE scan_batches (
  id         BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  exam_id    BIGINT NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
  label      TEXT NOT NULL DEFAULT '',
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_batches_exam ON scan_batches (exam_id);

CREATE TABLE answer_sheets (
  id           BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  exam_id      BIGINT NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
  student_id   BIGINT REFERENCES students(id),
  batch_id     BIGINT NOT NULL REFERENCES scan_batches(id),
  image_path   TEXT NOT NULL,
  align_status TEXT NOT NULL DEFAULT 'pending', -- ok/fallback/failed
  homography   JSONB,                        -- 本次配准矩阵，可复现
  created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_sheets_exam    ON answer_sheets (exam_id);
CREATE INDEX idx_sheets_student ON answer_sheets (student_id);
CREATE INDEX idx_sheets_status  ON answer_sheets (align_status);

CREATE TABLE sheet_blocks (
  id           BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  sheet_id     BIGINT NOT NULL REFERENCES answer_sheets(id) ON DELETE CASCADE,
  block_type   TEXT NOT NULL,
  question_no  INT,
  image_path   TEXT NOT NULL,
  bbox         JSONB NOT NULL,               -- 实际像素坐标
  created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_blocks_sheet ON sheet_blocks (sheet_id);

CREATE TABLE objective_answers (
  sheet_id    BIGINT NOT NULL REFERENCES answer_sheets(id) ON DELETE CASCADE,
  question_no INT NOT NULL,
  detected    TEXT,                         -- 识别出的选项
  uncertain   BOOLEAN NOT NULL DEFAULT FALSE,
  confirmed   TEXT,                         -- 老师复核后的最终值
  score       NUMERIC(6,2),
  PRIMARY KEY (sheet_id, question_no)
);
CREATE INDEX idx_obj_uncertain ON objective_answers (uncertain) WHERE uncertain = TRUE;

CREATE TABLE subjective_scores (
  sheet_id    BIGINT NOT NULL REFERENCES answer_sheets(id) ON DELETE CASCADE,
  question_no INT NOT NULL,
  score       NUMERIC(6,2) NOT NULL,
  comment     TEXT,
  marked_by   BIGINT REFERENCES teachers(id),
  marked_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (sheet_id, question_no)
);

CREATE TABLE score_details (
  exam_id     BIGINT NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
  student_id  BIGINT NOT NULL REFERENCES students(id),
  question_no INT NOT NULL,
  q_type      TEXT NOT NULL,                -- objective/subjective
  score       NUMERIC(6,2) NOT NULL,
  PRIMARY KEY (exam_id, student_id, question_no)
);
CREATE INDEX idx_details_exam ON score_details (exam_id);

CREATE TABLE scores (
  exam_id    BIGINT NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
  student_id BIGINT NOT NULL REFERENCES students(id),
  total      NUMERIC(6,2) NOT NULL,
  class_rank INT,
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (exam_id, student_id)
);
CREATE INDEX idx_scores_exam_total ON scores (exam_id, total DESC);

CREATE TABLE exam_statistics (
  exam_id    BIGINT NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
  stat_key   TEXT NOT NULL,                 -- avg / rate / distribution ...
  stat_value JSONB NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (exam_id, stat_key)
);

CREATE TABLE query_packages (
  id         BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  exam_id    BIGINT NOT NULL REFERENCES exams(id) ON DELETE CASCADE,
  file_name  TEXT NOT NULL,
  sha256     TEXT NOT NULL,
  created_by BIGINT REFERENCES teachers(id),
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
