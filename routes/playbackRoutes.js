const express = require('express');
const router = express.Router();

const GATEWAY_URL = process.env.GATEWAY_URL || 'http://127.0.0.1:8090';

// Proxy toàn bộ yêu cầu /api/playback sang API Gateway (Gate G4)
router.use('/api/playback', async (req, res) => {
    try {
        const targetUrl = `${GATEWAY_URL}/api/playback${req.url}`;
        const headers = { ...req.headers };
        delete headers.host;
        delete headers['content-length'];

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
