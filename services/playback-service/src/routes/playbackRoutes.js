const express = require('express');
const router = express.Router();
const controller = require('../controllers/playbackController');

// 1. Authorize playback & issue token
router.post(['/authorize', '/playback/authorize'], controller.authorizePlayback);

// 2. Verify token
router.get(['/token/verify/:token', '/playback/token/verify/:token'], controller.verifyPlaybackToken);

// 3. User entitlement check
router.get(['/entitlement', '/playback/entitlement'], controller.getUserEntitlement);

module.exports = router;
