-- M3：sheet_blocks 记录模板中的区块序号，便于识别/阅卷按索引定位对应区块
ALTER TABLE sheet_blocks ADD COLUMN IF NOT EXISTS block_index INT;
CREATE INDEX IF NOT EXISTS idx_blocks_sheet_index ON sheet_blocks (sheet_id, block_index);
