-- M3/M5：存疑选择题的逐题选项行裁剪图，供复核页直观展示填涂情况
ALTER TABLE objective_answers ADD COLUMN IF NOT EXISTS review_image_path TEXT;
