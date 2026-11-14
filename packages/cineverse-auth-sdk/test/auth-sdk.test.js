const { describe, it } = require('node:test');
const assert = require('node:assert');
const jwt = require('jsonwebtoken');
const {
    getCookieOptions,
    attachSession,
    revokeSession,
    verifySessionToken,
    COOKIE_NAME
} = require('../index');

const TEST_SECRET = 'super-secret-test-key-32-bytes-long!';

describe('CineVerse Auth SDK Tests', () => {
    describe('Cookie Options & Transport Security', () => {
        it('bật secure: true khi kết nối qua HTTPS hoặc header x-forwarded-proto', () => {
            const reqHttps = { secure: true, headers: {} };
            const optsHttps = getCookieOptions(reqHttps);
            assert.strictEqual(optsHttps.secure, true);
            assert.strictEqual(optsHttps.httpOnly, true);
            assert.strictEqual(optsHttps.sameSite, 'lax');

            const reqProxy = { secure: false, headers: { 'x-forwarded-proto': 'https' } };
            const optsProxy = getCookieOptions(reqProxy);
            assert.strictEqual(optsProxy.secure, true);
        });

        it('tắt secure trên HTTP nội bộ để browser không drop cookie', () => {
            const reqHttp = { secure: false, headers: {} };
            const optsHttp = getCookieOptions(reqHttp);
            assert.strictEqual(optsHttp.secure, false);
        });
    });

    describe('Single Active Session Invariant (SEC-02)', () => {
        const userId = 'user-uuid-123';
        const validSessionId = 'active-session-uuid-456';
        const validToken = jwt.sign(
            { id: userId, sessionId: validSessionId, role: 'user' },
            TEST_SECRET,
            { expiresIn: '1h' }
        );

        it('chấp nhận phiên khi session ID trong JWT trùng khớp với DB', async () => {
            const result = await verifySessionToken({
                token: validToken,
                jwtSecret: TEST_SECRET,
                getCurrentUser: async () => ({
                    id: userId,
                    activeSessionId: validSessionId,
                    isBlocked: false
                })
            });

            assert.strictEqual(result.valid, true);
            assert.strictEqual(result.user.id, userId);
        });

        it('TỪ CHỐI VÀ BÁO SESSION_REVOKED khi DB có session ID khác (mô phỏng đăng nhập thiết bị khác)', async () => {
            const result = await verifySessionToken({
                token: validToken,
                jwtSecret: TEST_SECRET,
                getCurrentUser: async () => ({
                    id: userId,
                    activeSessionId: 'different-device-session-789',
                    isBlocked: false
                })
            });

            assert.strictEqual(result.valid, false);
            assert.strictEqual(result.reason, 'SESSION_REVOKED_OR_REPLACED');
        });

        it('TỪ CHỐI NGHIÊM NGẶT khi DB không có active session (bảo vệ chống bypass khi null/empty)', async () => {
            const result = await verifySessionToken({
                token: validToken,
                jwtSecret: TEST_SECRET,
                getCurrentUser: async () => ({
                    id: userId,
                    activeSessionId: null, // User đã đăng xuất hoặc session bị thu hồi
                    isBlocked: false
                })
            });

            assert.strictEqual(result.valid, false);
            assert.strictEqual(result.reason, 'SESSION_REVOKED_OR_REPLACED');
        });

        it('từ chối khi token bị giả mạo hoặc sai chữ ký', async () => {
            const result = await verifySessionToken({
                token: validToken,
                jwtSecret: 'wrong-secret-key',
                getCurrentUser: async () => ({})
            });

            assert.strictEqual(result.valid, false);
            assert.strictEqual(result.reason, 'INVALID_TOKEN');
        });
    });
});
