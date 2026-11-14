const { describe, it } = require('node:test');
const assert = require('node:assert');
const {
    generateEd25519KeyPair,
    signContext,
    verifyContext
} = require('../index');

describe('CineVerse Context SDK (Ed25519 Trust Boundary)', () => {
    const { publicKeyPem, privateKeyPem } = generateEd25519KeyPair();

    it('ký số và xác thực thành công Context Token chuẩn', () => {
        const claims = {
            aud: 'catalog-service',
            sub: 'user-uuid-1234',
            role: 'admin',
            scopes: ['catalog:read', 'catalog:write'],
            sid: 'session-uuid-5678'
        };

        const token = signContext(claims, privateKeyPem);
        assert.ok(typeof token === 'string' && token.split('.').length === 3);

        const verified = verifyContext(token, publicKeyPem, 'catalog-service');
        assert.strictEqual(verified.sub, 'user-uuid-1234');
        assert.strictEqual(verified.role, 'admin');
        assert.deepStrictEqual(verified.scopes, ['catalog:read', 'catalog:write']);
    });

    it('TỪ CHỐI khi token bị sửa đổi dù chỉ 1 ký tự (Tampering check)', () => {
        const claims = {
            aud: 'catalog-service',
            sub: 'user-uuid-1234',
            role: 'user'
        };

        const token = signContext(claims, privateKeyPem);
        const parts = token.split('.');
        // Sửa 1 byte trong payload
        const tamperedPayload = parts[1].slice(0, -2) + 'AA';
        const tamperedToken = `${parts[0]}.${tamperedPayload}.${parts[2]}`;

        assert.throws(() => {
            verifyContext(tamperedToken, publicKeyPem, 'catalog-service');
        }, /Chữ ký Ed25519 của Context Token không hợp lệ/);
    });

    it('TỪ CHỐI khi Audience không khớp với service đích (Audience binding)', () => {
        const claims = {
            aud: 'playback-service', // Ký cho playback-service
            sub: 'user-uuid-1234',
            role: 'admin'
        };

        const token = signContext(claims, privateKeyPem);

        // Catalog service nhận token nhưng aud là playback-service -> phải reject!
        assert.throws(() => {
            verifyContext(token, publicKeyPem, 'catalog-service');
        }, /Audience không khớp/);
    });

    it('TỪ CHỐI khi Context Token đã hết hạn (Expiry check)', () => {
        const claims = {
            aud: 'catalog-service',
            sub: 'user-uuid-1234',
            ttlSeconds: -10 // Đã hết hạn 10 giây trước
        };

        const token = signContext(claims, privateKeyPem);

        assert.throws(() => {
            verifyContext(token, publicKeyPem, 'catalog-service');
        }, /Context Token đã hết hạn/);
    });
});
