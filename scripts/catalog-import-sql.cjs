#!/usr/bin/env node
// Sinh SQL nạp phim (định dạng document v1: deploy/seeds/movies_backup.json hoặc `mongoexport --jsonArray`)
// vào catalog Postgres. Idempotent theo slug. Chạy bằng role catalog_admin (owner bảng), ví dụ:
//   node scripts/catalog-import-sql.cjs deploy/seeds/movies_backup.json \
//     | docker exec -i cineverse-payment-db psql -v ON_ERROR_STOP=1 -U payment_admin -d cineverse_catalog
'use strict';
const fs = require('node:fs');
const crypto = require('node:crypto');

const lit = (v) => (v === null || v === undefined || v === '' ? 'NULL' : `'${String(v).replace(/'/g, "''")}'`);
const json = (v) => `${lit(JSON.stringify(v))}::jsonb`;
// UUID v5 (namespace OID) ổn định theo khóa, cùng thuật toán với catalog-service `admin::stable_id`
const NAMESPACE_OID = Buffer.from('6ba7b8129dad11d180b400c04fd430c8', 'hex');
const uuidFrom = (key) => {
    const h = crypto.createHash('sha1').update(Buffer.concat([NAMESPACE_OID, Buffer.from(key)])).digest();
    h[6] = (h[6] & 0x0f) | 0x50;
    h[8] = (h[8] & 0x3f) | 0x80;
    const x = h.subarray(0, 16).toString('hex');
    return `${x.slice(0, 8)}-${x.slice(8, 12)}-${x.slice(12, 16)}-${x.slice(16, 20)}-${x.slice(20, 32)}`;
};
const oid = (v) => (v && typeof v === 'object' ? v.$oid || String(v) : v);
const stripIds = (arr) => (Array.isArray(arr) ? arr.map(({ _id, ...rest }) => rest) : []);

function movieSql(m) {
    const legacyId = oid(m._id);
    const movieId = uuidFrom(`movie:${m.slug}`);
    const status = m.isDeleted ? 'archived' : m.isPublished === false ? 'draft' : 'published';
    const movieType = m.type === 'single' ? 'single' : 'series';
    const metadata = {
        genres: stripIds(m.genres), countries: stripIds(m.countries),
        actor: m.actor || [], director: m.director || [],
        legacy_type: m.type, legacy_status: m.status,
        episode_current: m.episode_current, episode_total: m.episode_total,
        quality: m.quality, lang: m.lang, time: m.time, trailer_url: m.trailer_url,
        rating: m.rating, vote_count: m.vote_count, view_count: m.view_count,
        is_featured: !!m.isFeatured, top10_rank: m.top10Rank ?? null,
    };
    const out = [`INSERT INTO movies (movie_id, legacy_mongo_id, tmdb_id, slug, title, origin_name, overview, poster_url, backdrop_url, release_year, movie_type, status, is_vip, metadata)
VALUES ('${movieId}', ${lit(legacyId)}, ${lit(m.tmdbId ?? m.tmdb?.id)}, ${lit(m.slug)}, ${lit(m.title)}, ${lit(m.origin_name)}, ${lit(m.overview)}, ${lit(m.poster_url)}, ${lit(m.backdrop_url)}, ${lit(m.year)}, '${movieType}', '${status}', ${m.isVip ? 'TRUE' : 'FALSE'}, ${json(metadata)})
ON CONFLICT (slug) DO UPDATE SET title = EXCLUDED.title, origin_name = EXCLUDED.origin_name, overview = EXCLUDED.overview,
  poster_url = EXCLUDED.poster_url, backdrop_url = EXCLUDED.backdrop_url, release_year = EXCLUDED.release_year,
  movie_type = EXCLUDED.movie_type, status = EXCLUDED.status, is_vip = EXCLUDED.is_vip, metadata = EXCLUDED.metadata, updated_at = NOW();`];

    // Gom tập theo slug qua mọi server; mỗi server cho 1 nguồn m3u8 và 1 nguồn embed (provider khác nhau)
    const episodes = new Map();
    for (const server of m.danh_sach_server || []) {
        for (const ep of server.server_data || []) {
            const slug = ep.slug || 'full';
            if (!episodes.has(slug)) episodes.set(slug, { name: ep.name || slug, sources: [] });
            const serverName = (server.server_name || 'Vietsub').slice(0, 64);
            if (ep.link_m3u8) episodes.get(slug).sources.push(['legacy-m3u8', serverName, 'm3u8', ep.link_m3u8]);
            if (ep.link_embed) episodes.get(slug).sources.push(['legacy-embed', serverName, 'iframe', ep.link_embed]);
        }
    }
    let n = 0;
    for (const [slug, ep] of episodes) {
        n += 1;
        const epId = uuidFrom(`episode:${movieId}:${slug}`);
        out.push(`INSERT INTO episodes (episode_id, movie_id, episode_number, slug, title, is_vip)
VALUES ('${epId}', '${movieId}', ${n}, ${lit(slug.slice(0, 128))}, ${lit(ep.name)}, ${m.isVip ? 'TRUE' : 'FALSE'})
ON CONFLICT (episode_id) DO UPDATE SET episode_number = EXCLUDED.episode_number, title = EXCLUDED.title, is_vip = EXCLUDED.is_vip, updated_at = NOW();`);
        for (const [provider, server, type, url] of ep.sources) {
            out.push(`INSERT INTO episode_stream_sources (episode_id, provider, server_name, stream_type, stream_url)
VALUES ('${epId}', '${provider}', ${lit(server)}, '${type}', ${lit(url)})
ON CONFLICT (episode_id, provider, server_name) DO UPDATE SET stream_url = EXCLUDED.stream_url, stream_type = EXCLUDED.stream_type;`);
        }
    }
    return out.join('\n');
}

if (require.main === module) {
    const file = process.argv[2];
    if (!file) {
        console.error('Usage: node scripts/catalog-import-sql.cjs <movies.json>');
        process.exit(2);
    }
    const movies = JSON.parse(fs.readFileSync(file, 'utf8'));
    process.stdout.write('BEGIN;\nSET ROLE catalog_admin;\n');
    for (const m of movies) if (m.slug && m.title) process.stdout.write(movieSql(m) + '\n');
    process.stdout.write('COMMIT;\n');
}

module.exports = { movieSql, uuidFrom };
