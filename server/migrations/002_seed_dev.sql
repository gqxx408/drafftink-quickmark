-- M0 验收种子数据：一套示例答题卡模板
-- 用 ON CONFLICT 保证可重复执行（templates(name, version) 唯一）
INSERT INTO templates (name, version, definition, base_image_path)
VALUES (
  '六年级数学期中答题卡',
  1,
  '{"template_id":"midterm_2026_grade6_math","name":"六年级数学期中答题卡","page_size":{"width":2480,"height":3508},"anchor":{"type":"four_corners","points":[[0,0],[1,0],[1,1],[0,1]]},"blocks":[{"type":"student_id","x":0.10,"y":0.05,"w":0.30,"h":0.08},{"type":"objective","x":0.10,"y":0.15,"w":0.80,"h":0.30,"questions":20,"options":["A","B","C","D"]},{"type":"subjective","id":1,"x":0.10,"y":0.50,"w":0.80,"h":0.15,"full_score":12},{"type":"subjective","id":2,"x":0.10,"y":0.70,"w":0.80,"h":0.20,"full_score":18}]}'::jsonb,
  'data/templates/midterm_2026_grade6_math.png'
)
ON CONFLICT (name, version) DO NOTHING;
