-- M3 阅卷：单张答题卡总分（学生级 scores 表留待 M4 绑定名册后聚合）
ALTER TABLE answer_sheets ADD COLUMN IF NOT EXISTS total_score NUMERIC(6,2);
