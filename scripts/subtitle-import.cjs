#!/usr/bin/env node
// Nạp phụ đề softsub (WebVTT) cho một tập phim vào catalog Postgres.
// Tự chạy psql (CATALOG_PSQL, mặc định docker exec vào cineverse-payment-db, SET ROLE catalog_admin).
//
//   node scripts/subtitle-import.cjs <movieSlug> <episodeSlug> <file.srt|file.vtt> \
//       [--lang vi] [--label "Tiếng Việt"] [--default]
//
// Idempotent theo (episode_id, language_code, label). File .srt được convert sang WebVTT.
'use strict';
const fs = require('node:fs');
const { run, lit } = require('./lib/catalogStore.cjs');

function usage() {
    console.error('Cách dùng: node scripts/subtitle-import.cjs <movieSlug> <episodeSlug> <file.srt|file.vtt> [--lang vi] [--label "..."] [--default]');
    process.exit(1);
}

const args = process.argv.slice(2);
const positional = [];
const opts = { lang: 'vi', label: '', isDefault: false };
for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a === '--lang') opts.lang = args[++i];
    else if (a === '--label') opts.label = args[++i];
    else if (a === '--default') opts.isDefault = true;
    else if (a.startsWith('--')) usage();
    else positional.push(a);
}
const [movieSlug, episodeSlug, filePath] = positional;
if (!movieSlug || !episodeSlug || !filePath) usage();

// ---- Đọc & chuẩn hóa phụ đề về WebVTT ----
let raw = fs.readFileSync(filePath, 'utf8').replace(/^\uFEFF/, '');
const isSrt = /\.srt$/i.test(filePath);
let vtt;
if (/^WEBVTT/i.test(raw.trimStart())) {
    vtt = raw.trimStart();
} else {
    // SRT -> VTT: đổi dấu , thành . trong mốc thời gian, bỏ số thứ tự cue là tùy chọn
    vtt = 'WEBVTT\n\n' + raw
        .replace(/\r\n/g, '\n')
        .split(/\n\s*\n/)
        .map((block) => block.replace(/(\d{2}:\d{2}:\d{2}),(\d{3})/g, '$1.$2'))
        .join('\n\n')
        .trim() + '\n';
}
if (!vtt.includes('-->')) {
    console.error('[-] File không chứa cue thời gian (-->) nào.');
    process.exit(1);
}
void isSrt;

// ---- Resolve episode ----
const epId = run(
    `SELECT e.episode_id FROM episodes e JOIN movies m ON e.movie_id = m.movie_id
     WHERE m.slug = ${lit(movieSlug)} AND e.slug = ${lit(episodeSlug)} LIMIT 1;`
);
if (!epId) {
    console.error(`[-] Không tìm thấy tập "${episodeSlug}" của phim "${movieSlug}" trong catalog.`);
    process.exit(1);
}

const label = opts.label || `Phụ đề ${opts.lang.toUpperCase()}`;
const stmts = [];
if (opts.isDefault) {
    // Chỉ một track mặc định mỗi tập
    stmts.push(`UPDATE episode_subtitles SET is_default = FALSE, updated_at = NOW() WHERE episode_id = ${lit(epId)};`);
}
stmts.push(
    `INSERT INTO episode_subtitles (episode_id, language_code, label, format, content, is_default)
     VALUES (${lit(epId)}, ${lit(opts.lang)}, ${lit(label)}, 'vtt', ${lit(vtt)}, ${opts.isDefault ? 'TRUE' : 'FALSE'})
     ON CONFLICT (episode_id, language_code, label)
     DO UPDATE SET content = EXCLUDED.content, format = 'vtt', is_default = EXCLUDED.is_default, updated_at = NOW();`
);

run(`BEGIN;\n${stmts.join('\n')}\nCOMMIT;`);
console.log(`[+] Đã nạp phụ đề "${label}" (${opts.lang}) cho ${movieSlug}/${episodeSlug} (episode ${epId}).`);
