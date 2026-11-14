const axios = require('axios');

const GATEWAY_URL = process.env.GATEWAY_URL || 'http://127.0.0.1:8090';

// Axios instance kết nối tới API Gateway
const gatewayClient = axios.create({
    baseURL: GATEWAY_URL,
    timeout: 8000,
    headers: {
        'Accept': 'application/json',
        'Content-Type': 'application/json'
    }
});

// Helper forward cookies và headers người dùng kèm Real IP & User-Agent
function makeHeaders(req) {
    const headers = {};
    if (!req) return headers;

    if (req.headers && req.headers.cookie) {
        headers['Cookie'] = req.headers.cookie;
    }
    if (req.headers && req.headers.authorization) {
        headers['Authorization'] = req.headers.authorization;
    }
    if (req.user && (req.user._id || req.user.id)) {
        headers['x-user-id'] = String(req.user._id || req.user.id);
        headers['x-user-role'] = req.user.role || 'user';
        if (req.user.activeSessionId) {
            headers['x-session-id'] = req.user.activeSessionId;
        }
    }

    const clientIp = (req.headers && req.headers['cf-connecting-ip']) ||
                     (req.headers && req.headers['x-forwarded-for'] ? req.headers['x-forwarded-for'].split(',')[0].trim() : null) ||
                     (req.headers && req.headers['x-real-ip']) ||
                     req.ip ||
                     req.socket?.remoteAddress;
    if (clientIp) {
        headers['x-forwarded-for'] = clientIp;
        headers['x-real-ip'] = clientIp;
    }
    if (req.headers && req.headers['user-agent']) {
        headers['user-agent'] = req.headers['user-agent'];
    }
    return headers;
}

const bffService = {
    // ==========================================
    // 1. CATALOG DOMAIN (Catalog Service)
    // ==========================================
    async getMovies(params = {}, req = null) {
        try {
            const res = await gatewayClient.get('/api/movies', {
                params,
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error('[BFF] getMovies error:', err.message);
            return { success: false, movies: [], total: 0, totalPages: 1 };
        }
    },

    async getMovieDetail(id, req = null) {
        try {
            const res = await gatewayClient.get(`/api/movies/${encodeURIComponent(id)}`, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error(`[BFF] getMovieDetail (${id}) error:`, err.message);
            return null;
        }
    },

    async searchMovies(keyword, page = 1, req = null) {
        try {
            const res = await gatewayClient.get('/api/movies/search', {
                params: { q: keyword, page },
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error('[BFF] searchMovies error:', err.message);
            return { success: false, movies: [], total: 0 };
        }
    },

    async getGenres() {
        try {
            const res = await gatewayClient.get('/api/movies/genres');
            return res.data.genres || [];
        } catch (err) {
            console.error('[BFF] getGenres error:', err.message);
            return [];
        }
    },

    async incrementView(movieId, req = null) {
        try {
            const res = await gatewayClient.post(`/api/movies/${encodeURIComponent(movieId)}/view`, {}, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error(`[BFF] incrementView (${movieId}) error:`, err.message);
            return { success: false };
        }
    },

    // ==========================================
    // 2. PLAYBACK DOMAIN (Playback Service)
    // ==========================================
    async authorizePlayback(movieId, episodeSlug = 'tap-1', req = null) {
        try {
            const res = await gatewayClient.post('/api/playback/authorize', {
                movieId,
                episodeSlug
            }, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error('[BFF] authorizePlayback error:', err.message);
            return { success: false, canWatchFull: false, previewLimitSeconds: 300 };
        }
    },

    async getUserEntitlement(req = null) {
        try {
            const res = await gatewayClient.get('/api/playback/entitlement', {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error('[BFF] getUserEntitlement error:', err.message);
            return { isVip: false, role: 'guest' };
        }
    },

    // ==========================================
    // 3. USER ACTIVITY DOMAIN (Activity Service)
    // ==========================================
    async getFavorites(req) {
        try {
            const res = await gatewayClient.get('/api/favorites', {
                headers: makeHeaders(req)
            });
            return res.data.favorites || [];
        } catch (err) {
            console.error('[BFF] getFavorites error:', err.message);
            return [];
        }
    },

    async addFavorite(movieData, req) {
        try {
            const res = await gatewayClient.post('/api/favorites', movieData, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error('[BFF] addFavorite error:', err.message);
            throw err;
        }
    },

    async removeFavorite(movieId, req) {
        try {
            const res = await gatewayClient.delete(`/api/favorites/${encodeURIComponent(movieId)}`, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error('[BFF] removeFavorite error:', err.message);
            throw err;
        }
    },

    async getWatchHistory(req) {
        try {
            const res = await gatewayClient.get('/api/history', {
                headers: makeHeaders(req)
            });
            return res.data.history || [];
        } catch (err) {
            console.error('[BFF] getWatchHistory error:', err.message);
            return [];
        }
    },

    async saveWatchProgress(historyData, req) {
        try {
            const res = await gatewayClient.post('/api/history', historyData, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error('[BFF] saveWatchProgress error:', err.message);
            throw err;
        }
    },

    async removeWatchHistory(movieId, req) {
        try {
            const res = await gatewayClient.delete(`/api/history/${encodeURIComponent(movieId)}`, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error('[BFF] removeWatchHistory error:', err.message);
            throw err;
        }
    },

    async savePreferences(preferences, req) {
        try {
            const res = await gatewayClient.post('/api/preferences', { preferences }, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error('[BFF] savePreferences error:', err.message);
            throw err;
        }
    },

    // ==========================================
    // 4. PAYMENT DOMAIN (Payment Service)
    // ==========================================
    async getVipPlans() {
        try {
            const res = await gatewayClient.get('/api/payment/plans');
            return res.data.plans || [];
        } catch (err) {
            console.error('[BFF] getVipPlans error:', err.message);
            return [];
        }
    },

    async createPaymentOrder(planCode, paymentMethod = 'vietqr', req = null) {
        try {
            const res = await gatewayClient.post('/api/payment/create-order', {
                planCode,
                paymentMethod
            }, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error('[BFF] createPaymentOrder error:', err.message);
            if (err.response && err.response.data) {
                return err.response.data;
            }
            throw err;
        }
    },

    async createOrder(planCode, paymentMethod = 'vietqr', req = null) {
        return this.createPaymentOrder(planCode, paymentMethod, req);
    },

    async checkPaymentStatus(orderCode, req = null) {
        try {
            const res = await gatewayClient.get(`/api/payment/check-status/${encodeURIComponent(orderCode)}`, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error('[BFF] checkPaymentStatus error:', err.message);
            return { success: false, status: 'unknown' };
        }
    },

    async checkOrderStatus(orderCode, req = null) {
        return this.checkPaymentStatus(orderCode, req);
    },

    // ==========================================
    // 5. IDENTITY DOMAIN (Identity Service)
    // ==========================================
    async login(identifierOrPayload, passwordArg, req = null) {
        try {
            let identifier = identifierOrPayload;
            let password = passwordArg;
            if (typeof identifierOrPayload === 'object' && identifierOrPayload !== null) {
                identifier = identifierOrPayload.identifier || identifierOrPayload.usernameOrEmail;
                password = identifierOrPayload.password;
            }

            const res = await gatewayClient.post('/api/auth/login', {
                identifier,
                password
            }, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            if (err.response && err.response.data) {
                return err.response.data;
            }
            throw err;
        }
    },

    async register(username, email, password, req = null) {
        try {
            const res = await gatewayClient.post('/api/auth/register', {
                username,
                email,
                password
            }, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            if (err.response && err.response.data) {
                return err.response.data;
            }
            throw err;
        }
    },

    async logout(req) {
        try {
            const res = await gatewayClient.post('/api/auth/logout', {}, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error('[BFF] logout error:', err.message);
            return { success: true };
        }
    },

    async getCurrentUser(req) {
        try {
            const res = await gatewayClient.get('/api/auth/me', {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            console.error('[BFF] getCurrentUser error:', err.message);
            return null;
        }
    },

    async postOnboarding(preferences, age, req) {
        try {
            const res = await gatewayClient.post('/api/auth/onboarding', {
                genres: preferences,
                preferences: preferences,
                age
            }, {
                headers: makeHeaders(req)
            });
            return res.data;
        } catch (err) {
            if (err.response && err.response.data) {
                return err.response.data;
            }
            throw err;
        }
    }
};

module.exports = bffService;
