const express = require('express');
const router = express.Router();

const GATEWAY_URL = process.env.GATEWAY_URL || 'http://127.0.0.1:8090';
const PLAYBACK_PREFIX = '/api/playback';

// Trả về URL đích an toàn trên Gateway, hoặc null nếu đường dẫn cố thoát khỏi /api/playback
function buildPlaybackTargetUrl(reqUrl) {
    const queryIndex = reqUrl.indexOf('?');
    const rawPath = queryIndex === -1 ? reqUrl : reqUrl.slice(0, queryIndex);
    const query = queryIndex === -1 ? '' : reqUrl.slice(queryIndex);

    if (rawPath !== '' && !rawPath.startsWith('/')) return null;

    let decoded = rawPath;
    try {
        for (let i = 0; i < 5; i++) {
            const next = decodeURIComponent(decoded);
            if (next === decoded) break;
            decoded = next;
        }
    } catch (_err) {
        return null;
    }
    if (decoded !== decodeURIComponent(decoded) || decoded.includes('\\')) return null;
    if (decoded.split('/').some((seg) => seg === '.' || seg === '..')) return null;

    const base = new URL(GATEWAY_URL);
    const target = new URL(`${PLAYBACK_PREFIX}${rawPath}${query}`, base);
    if (target.origin !== base.origin) return null;
    if (target.pathname !== PLAYBACK_PREFIX && !target.pathname.startsWith(`${PLAYBACK_PREFIX}/`)) return null;
    return target;
}

// Proxy toàn bộ yêu cầu /api/playback sang API Gateway (Gate G4)
router.use('/api/playback', async (req, res) => {
    try {
        const targetUrl = buildPlaybackTargetUrl(req.url);
        if (!targetUrl) {
            return res.status(404).json({ success: false, message: 'Không tìm thấy tài nguyên.' });
        }
        const headers = { ...req.headers };
        delete headers.host;
        delete headers['content-length'];
        // Express giữ header chữ thường; để lại sẽ thành "content-type" trùng với Content-Type bên dưới -> service trả 415
        delete headers['content-type'];

        const hasBody = ['POST', 'PUT', 'PATCH'].includes(req.method) && req.body && Object.keys(req.body).length > 0;
        const response = await fetch(targetUrl, {
            method: req.method,
            headers: {
                ...headers,
                'Content-Type': 'application/json'
            },
            body: hasBody ? JSON.stringify(req.body) : undefined
        });

        const data = await response.json().catch(() => ({}));
        return res.status(response.status).json(data);
    } catch (err) {
        return res.status(502).json({
            success: false,
            message: 'Không thể kết nối Playback qua API Gateway: ' + err.message
        });
    }
});

module.exports = router;
module.exports.buildPlaybackTargetUrl = buildPlaybackTargetUrl;
