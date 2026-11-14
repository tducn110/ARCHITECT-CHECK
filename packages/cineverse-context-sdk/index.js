const crypto = require('crypto');

const HEADER_NAME = 'x-cineverse-context';
const DEFAULT_ISSUER = 'cineverse-api-gateway';
const DEFAULT_TTL_SECONDS = 30; // Short-lived trust token

/**
 * Helper Base64URL encode/decode
 */
function base64UrlEncode(buffer) {
    return buffer.toString('base64')
        .replace(/=/g, '')
        .replace(/\+/g, '-')
        .replace(/\//g, '_');
}

function base64UrlDecode(str) {
    let base64 = str.replace(/-/g, '+').replace(/_/g, '/');
    while (base64.length % 4) {
        base64 += '=';
    }
    return Buffer.from(base64, 'base64');
}

/**
 * Sinh cặp khóa Ed25519
 */
function generateEd25519KeyPair() {
    const { publicKey, privateKey } = crypto.generateKeyPairSync('ed25519');
    return {
        publicKeyPem: publicKey.export({ type: 'spki', format: 'pem' }),
        privateKeyPem: privateKey.export({ type: 'pkcs8', format: 'pem' }),
        publicKeyRaw: publicKey.export({ type: 'spki', format: 'der' }).subarray(-32), // Raw 32-byte public key
        privateKeyRaw: privateKey.export({ type: 'pkcs8', format: 'der' }).subarray(-32)
    };
}

/**
 * Ký số Verified Context bằng khóa riêng Ed25519 (Compact JWS EdDSA)
 */
function signContext(claims, privateKey) {
    if (!claims.sub) throw new Error('Context claims bắt buộc có subject (sub).');
    if (!claims.aud) throw new Error('Context claims bắt buộc có audience (aud).');

    const now = Math.floor(Date.now() / 1000);
    const ttl = claims.ttlSeconds || DEFAULT_TTL_SECONDS;

    const header = {
        alg: 'EdDSA',
        typ: 'JWT'
    };

    const payload = {
        iss: claims.iss || DEFAULT_ISSUER,
        aud: claims.aud,
        sub: String(claims.sub),
        role: claims.role || 'user',
        scopes: Array.isArray(claims.scopes) ? claims.scopes : [],
        sid: claims.sid || null,
        requestId: claims.requestId || crypto.randomUUID(),
        iat: now,
        nbf: now,
        exp: now + ttl,
        jti: crypto.randomUUID()
    };

    const encodedHeader = base64UrlEncode(Buffer.from(JSON.stringify(header)));
    const encodedPayload = base64UrlEncode(Buffer.from(JSON.stringify(payload)));
    const signingInput = Buffer.from(`${encodedHeader}.${encodedPayload}`);

    const signature = crypto.sign(null, signingInput, privateKey);
    const encodedSignature = base64UrlEncode(signature);

    return `${encodedHeader}.${encodedPayload}.${encodedSignature}`;
}

/**
 * Xác minh chữ ký Ed25519 và kiểm tra tính hợp lệ của Context Token
 */
function verifyContext(token, publicKey, expectedAudience = null) {
    if (!token || typeof token !== 'string') {
        throw new Error('Context token không hợp lệ hoặc thiếu.');
    }

    const parts = token.split('.');
    if (parts.length !== 3) {
        throw new Error('Context token không đúng định dạng Compact JWS (3 phần).');
    }

    const [encodedHeader, encodedPayload, encodedSignature] = parts;
    const signingInput = Buffer.from(`${encodedHeader}.${encodedPayload}`);
    const signature = base64UrlDecode(encodedSignature);

    const isVerified = crypto.verify(null, signingInput, publicKey, signature);
    if (!isVerified) {
        throw new Error('Chữ ký Ed25519 của Context Token không hợp lệ.');
    }

    const payloadJson = base64UrlDecode(encodedPayload).toString('utf8');
    const payload = JSON.parse(payloadJson);

    const now = Math.floor(Date.now() / 1000);

    if (payload.exp && now > payload.exp) {
        throw new Error(`Context Token đã hết hạn (exp: ${payload.exp}, now: ${now}).`);
    }

    if (payload.nbf && now < payload.nbf) {
        throw new Error(`Context Token chưa có hiệu lực (nbf: ${payload.nbf}, now: ${now}).`);
    }

    if (expectedAudience && payload.aud !== expectedAudience) {
        throw new Error(`Audience không khớp (kỳ vọng: ${expectedAudience}, nhận: ${payload.aud}).`);
    }

    return payload;
}

module.exports = {
    HEADER_NAME,
    DEFAULT_ISSUER,
    generateEd25519KeyPair,
    signContext,
    verifyContext,
    base64UrlEncode,
    base64UrlDecode
};
