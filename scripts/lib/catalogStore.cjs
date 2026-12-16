// Ghi/đọc catalog Postgres cho các script crawl/sync (thay Mongo `Movie`). Chạy qua psql với quyền owner bảng
// (catalog_admin). Lệnh psql cấu hình bằng CATALOG_PSQL, mặc định chạy trong container Postgres của stack v2.
// shortcut: gọi psql CLI cho từng truy vấn (đủ cho batch vài trăm phim); cần driver pg nếu đưa vào request path.
'use strict';
const { spawnSync } = require('node:child_process');
const { movieSql } = require('../catalog-import-sql.cjs');

const PSQL = (process.env.CATALOG_PSQL ||
    'docker exec -i cineverse-payment-db psql -U payment_admin -d cineverse_catalog').split(/\s+/);

const lit = (v) => (v === null || v === undefined ? 'NULL' : `'${String(v).replace(/'/g, "''")}'`);

function run(sql) {
    const res = spawnSync(PSQL[0], [...PSQL.slice(1), '-v', 'ON_ERROR_STOP=1', '-qtAX'], {
        input: `SET ROLE catalog_admin;\n${sql}\n`, encoding: 'utf8'
    });
    if (res.status !== 0) throw new Error(`psql lỗi: ${res.stderr || res.error}`);
    return res.stdout.trim();
}

module.exports = {
    run,
    lit,
    count: () => Number(run('SELECT COUNT(*) FROM movies;')),
    existsSlug: (slug) => run(`SELECT 1 FROM movies WHERE slug = ${lit(slug)};`) === '1',
    existsTmdb: (tmdbId) => /^\d+$/.test(String(tmdbId)) && run(`SELECT 1 FROM movies WHERE tmdb_id = ${Number(tmdbId)};`) === '1',
    /** Tìm phim theo TMDB id hoặc đúng tiêu đề (không phân biệt hoa thường); trả slug hoặc null */
    findSlugByTmdbOrTitle(tmdbId, title) {
        const byTmdb = /^\d+$/.test(String(tmdbId)) ? `tmdb_id = ${Number(tmdbId)}` : 'FALSE';
        return run(`SELECT slug FROM movies WHERE ${byTmdb} OR lower(title) = lower(${lit(title)}) LIMIT 1;`) || null;
    },
    /** Upsert phim theo định dạng document v1 (cùng mapping với scripts/catalog-import-sql.cjs) */
    upsert: (doc) => run(`BEGIN;\n${movieSql(doc)}\nCOMMIT;`),
    clearTop10: () => run(`UPDATE movies SET metadata = metadata - 'top10_rank' WHERE metadata ? 'top10_rank';`),
    setTop10(slug, rank, { tmdbId, rating } = {}) {
        const patch = { top10_rank: rank, ...(rating ? { rating } : {}) };
        run(`UPDATE movies SET metadata = COALESCE(metadata, '{}'::jsonb) || ${lit(JSON.stringify(patch))}::jsonb,
             tmdb_id = COALESCE(tmdb_id, ${/^\d+$/.test(String(tmdbId)) ? Number(tmdbId) : 'NULL'}), updated_at = NOW()
             WHERE slug = ${lit(slug)};`);
    }
};
