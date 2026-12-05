require('dotenv').config();
const { getJwtSecret } = require('./middlewares/authMiddleware');

// Từ chối khởi động khi JWT_SECRET thiếu hoặc dùng giá trị mặc định công khai
getJwtSecret();
const app = require('./app');

const PORT = process.env.PORT || 5000;

// Web là BFF thuần: không giữ kết nối DB. Đồng bộ Top 10 TMDB chạy ngoài web (cron host): `npm run sync:top10`
app.listen(PORT, () => {
    console.log(`🚀 Server đang chạy tại: http://localhost:${PORT}`);
});
