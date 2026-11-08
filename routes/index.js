const express = require('express');
const router = express.Router();

const movieRoutes = require('./movieRoutes');
const favoriteRoutes = require('./favoriteRoutes');
const authRoutes = require('./authRoutes');
const watchHistoryRoutes = require('./watchHistoryRoutes');
const adminRoutes = require('./adminRoutes');
const paymentRoutes = require('./paymentRoutes');
const playbackRoutes = require('./playbackRoutes');

router.use('/', movieRoutes);
router.use('/', favoriteRoutes);
router.use('/', authRoutes);
router.use('/', watchHistoryRoutes);
router.use('/', paymentRoutes);
router.use('/', playbackRoutes);
router.use('/admin', adminRoutes);

module.exports = router;
