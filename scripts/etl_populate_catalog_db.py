#!/usr/bin/env python3
import json
import re
import subprocess
import uuid

def run_psql(db, sql):
    cmd = [
        "docker", "exec", "-i", "cineverse-payment-db",
        "psql", "-U", "payment_admin", "-d", db, "-t", "-A", "-c", sql
    ]
    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"psql error in {db}: {res.stderr}\nSQL was: {sql[:100]}...")
    return res.stdout.strip()

def get_movies_json():
    sql = "SELECT json_agg(m) FROM (SELECT * FROM movies) m;"
    out = run_psql("cineverse_core", sql)
    if not out:
        return []
    return json.loads(out)

def parse_ep_num(name):
    if not name or name.strip().lower() in ("full", "full hd", "phim lẻ"):
        return 0
    match = re.search(r'\d+', name)
    if match:
        return int(match.group())
    return 0

def main():
    print("[ETL] Reading movies from cineverse_core...")
    movies = get_movies_json()
    print(f"[ETL] Found {len(movies)} movies in cineverse_core.")

    inserted_movies = 0
    inserted_episodes = 0
    inserted_sources = 0

    for m in movies:
        movie_uuid = str(uuid.uuid5(uuid.NAMESPACE_DNS, f"cineverse.movie.{m['id']}"))
        legacy_id = m['id']
        tmdb_id = m.get('tmdb_id')
        tmdb_val = str(tmdb_id) if tmdb_id is not None else "NULL"
        slug = m['slug'].replace("'", "''")
        title = m['title'].replace("'", "''")
        origin_name = (m.get('origin_name') or '').replace("'", "''")
        overview = (m.get('overview') or '').replace("'", "''")
        poster = (m.get('poster_url') or '').replace("'", "''")
        backdrop = (m.get('backdrop_url') or '').replace("'", "''")
        year = m.get('year') or 2026
        m_type = 'series' if m.get('type') == 'series' else 'single'
        status = 'published' if m.get('is_published', True) and not m.get('is_deleted', False) else 'draft'
        is_vip = "TRUE" if m.get('is_vip') else "FALSE"
        
        meta = {
            "genres": m.get('genres', []),
            "actor": m.get('actor', []),
            "director": m.get('director', [])
        }
        meta_json = json.dumps(meta).replace("'", "''")

        sql_movie = f"""
        INSERT INTO movies (
            movie_id, legacy_mongo_id, tmdb_id, slug, title, origin_name,
            overview, poster_url, backdrop_url, release_year, movie_type,
            status, is_vip, metadata, created_at, updated_at
        ) VALUES (
            '{movie_uuid}', '{legacy_id}', {tmdb_val}, '{slug}', '{title}', '{origin_name}',
            '{overview}', '{poster}', '{backdrop}', {year}, '{m_type}',
            '{status}', {is_vip}, '{meta_json}'::jsonb, NOW(), NOW()
        ) ON CONFLICT (slug) DO UPDATE SET
            title = EXCLUDED.title,
            updated_at = NOW();
        """
        run_psql("cineverse_catalog", sql_movie)
        inserted_movies += 1

        servers = m.get('danh_sach_server') or []
        if isinstance(servers, str):
            try:
                servers = json.loads(servers)
            except Exception:
                servers = []

        episodes_map = {}
        for s in servers:
            s_name = (s.get('server_name') or 'Default Server').replace("'", "''")
            s_data = s.get('server_data') or []

            for ep in s_data:
                ep_name = ep.get('name') or 'Tập 1'
                ep_num = parse_ep_num(ep_name)
                ep_slug = (ep.get('slug') or f"tap-{ep_num}").replace("'", "''")
                ep_title = ep_name.replace("'", "''")

                if ep_num not in episodes_map:
                    ep_uuid = str(uuid.uuid5(uuid.NAMESPACE_DNS, f"cineverse.ep.{movie_uuid}.{ep_num}"))
                    sql_ep = f"""
                    INSERT INTO episodes (
                        episode_id, movie_id, episode_number, slug, title, is_vip, created_at, updated_at
                    ) VALUES (
                        '{ep_uuid}', '{movie_uuid}', {ep_num}, '{ep_slug}', '{ep_title}', {is_vip}, NOW(), NOW()
                    ) ON CONFLICT (movie_id, episode_number) DO UPDATE SET
                        title = EXCLUDED.title;
                    """
                    run_psql("cineverse_catalog", sql_ep)
                    episodes_map[ep_num] = ep_uuid
                    inserted_episodes += 1

                episode_id = episodes_map[ep_num]

                m3u8_url = ep.get('link_m3u8')
                embed_url = ep.get('link_embed')

                if m3u8_url:
                    clean_m3u8 = m3u8_url.replace("'", "''")
                    sql_src = f"""
                    INSERT INTO episode_stream_sources (
                        episode_id, provider, server_name, stream_type, stream_url, is_active, last_checked_at
                    ) VALUES (
                        '{episode_id}', 'ophim', '{s_name}', 'm3u8', '{clean_m3u8}', TRUE, NOW()
                    ) ON CONFLICT (episode_id, provider, server_name) DO UPDATE SET
                        stream_url = EXCLUDED.stream_url,
                        last_checked_at = NOW();
                    """
                    run_psql("cineverse_catalog", sql_src)
                    inserted_sources += 1

                if embed_url:
                    clean_embed = embed_url.replace("'", "''")
                    sql_embed = f"""
                    INSERT INTO episode_stream_sources (
                        episode_id, provider, server_name, stream_type, stream_url, is_active, last_checked_at
                    ) VALUES (
                        '{episode_id}', 'vidsrc', '{s_name} (Embed)', 'iframe', '{clean_embed}', TRUE, NOW()
                    ) ON CONFLICT (episode_id, provider, server_name) DO UPDATE SET
                        stream_url = EXCLUDED.stream_url,
                        last_checked_at = NOW();
                    """
                    run_psql("cineverse_catalog", sql_embed)
                    inserted_sources += 1

    print(f"[ETL Complete] Movies: {inserted_movies}, Episodes: {inserted_episodes}, Stream Sources: {inserted_sources}")

if __name__ == "__main__":
    main()
