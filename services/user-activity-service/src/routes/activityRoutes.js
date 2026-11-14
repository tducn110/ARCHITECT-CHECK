const express = require('express');
const controller = require('../controllers/activityController');

const favoritesRouter = express.Router();
favoritesRouter.get(['/', '/favorites'], controller.getFavorites);
favoritesRouter.post(['/', '/favorites'], controller.addFavorite);
favoritesRouter.delete(['/:movieId', '/favorites/:movieId'], controller.removeFavorite);

const historyRouter = express.Router();
historyRouter.get(['/', '/history'], controller.getWatchHistory);
historyRouter.post(['/', '/history'], controller.recordProgress);
historyRouter.delete(['/:movieId', '/history/:movieId'], controller.deleteHistoryItem);

const preferencesRouter = express.Router();
preferencesRouter.get(['/', '/preferences'], controller.getPreferences);
preferencesRouter.put(['/', '/preferences'], controller.updatePreferences);

module.exports = {
    favoritesRouter,
    historyRouter,
    preferencesRouter
};
