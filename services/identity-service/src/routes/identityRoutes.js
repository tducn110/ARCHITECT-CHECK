const express = require('express');
const router = express.Router();
const controller = require('../controllers/identityController');

// Public Auth APIs
router.post('/register', controller.register);
router.post('/login', controller.login);
router.post('/logout', controller.logout);

// Protected APIs (Gateway forwards authenticated headers)
router.get('/me', controller.getCurrentUser);
router.post('/onboarding', controller.postOnboarding);
router.get('/audit-logs', controller.getAuditLogs);

// Internal Service APIs (used by Gateway / other microservices)
router.post('/internal/validate-session', controller.validateSession);

module.exports = router;
