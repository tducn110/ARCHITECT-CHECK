-- Trường hiển thị của gói VIP (trước đây chỉ có trong Mongo vipplans), dùng cho trang /pricing và /admin/plans
ALTER TABLE vip_plans ADD COLUMN IF NOT EXISTS original_price INT NOT NULL DEFAULT 0;
ALTER TABLE vip_plans ADD COLUMN IF NOT EXISTS badge VARCHAR(100) NOT NULL DEFAULT '';
ALTER TABLE vip_plans ADD COLUMN IF NOT EXISTS description TEXT NOT NULL DEFAULT '';
ALTER TABLE vip_plans ADD COLUMN IF NOT EXISTS features JSONB NOT NULL DEFAULT '[]'::jsonb;
ALTER TABLE vip_plans ADD COLUMN IF NOT EXISTS is_popular BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE vip_plans ADD COLUMN IF NOT EXISTS updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW();

UPDATE vip_plans SET original_price = 69000, badge = 'Gói Trải Nghiệm',
    description = 'Trải nghiệm toàn bộ kho phim đỉnh cao không giới hạn',
    features = '["Xem phim không giới hạn 5 phút","Mở khóa Server 1 & Server 2","Chất lượng Full HD / 4K sắc nét","Không quảng cáo ngắt quãng"]'::jsonb
WHERE code = 'vip_1month' AND features = '[]'::jsonb;
UPDATE vip_plans SET original_price = 207000, badge = 'Tiết kiệm 37%',
    description = 'Gói xem phim tiêu chuẩn dài hạn được yêu thích nhất',
    features = '["Xem phim không giới hạn 5 phút","Tốc độ tải phim ưu tiên băng thông cao","Chất lượng Full HD / 4K sắc nét","Tiết kiệm 37% so với gia hạn từng tháng"]'::jsonb
WHERE code = 'vip_3month' AND features = '[]'::jsonb;
UPDATE vip_plans SET original_price = 828000, badge = 'Phổ Biến Nhất', is_popular = TRUE,
    description = 'Thưởng thức điện ảnh trọn vẹn 365 ngày với mức giá ưu đãi nhất',
    features = '["Quyền lợi VIP trọn vẹn 365 ngày","Tận hưởng kho phim VIP độc quyền","Ưu tiên băng thông máy chủ cao nhất","Tiết kiệm tới 40% chi phí cả năm"]'::jsonb
WHERE code = 'vip_1year' AND features = '[]'::jsonb;
