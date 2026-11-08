const express = require('express');
const router = express.Router();
const controller = require('../controllers/catalogController');

// 1. Public Movies APIs (Specific paths first)
router.get(['/search', '/movies/search'], controller.searchMovies);
router.get(['/genres', '/movies/genres'], controller.getGenres);

// 2. Admin APIs
router.get(['/admin/movies/list', '/admin/list', '/admin/movies'], controller.getAdminMovies);
router.post(['/admin/movies', '/admin/create', '/'], controller.createMovie);
router.put(['/admin/movies/:id/publish', '/admin/:id/publish', '/:id/publish'], controller.togglePublish);

// 3. Public Movies List & Detail
router.get(['/movies', '/'], controller.getMovies);
router.get(['/movies/:id', '/:id'], controller.getMovieDetail);

// 4. Internal Services API (Playback only)
router.get(['/internal/movies/:id/source', '/internal/:id/source'], controller.getInternalMovieSource);

module.exports = router;
