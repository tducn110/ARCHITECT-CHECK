const crypto = require('crypto');
const { signContext } = require('../packages/cineverse-context-sdk');

const { publicKey, privateKey } = crypto.generateKeyPairSync('ed25519');
const pubKeyRaw = publicKey.export({ type: 'spki', format: 'der' }).subarray(-32);

const token = signContext({
    aud: 'catalog-service',
    sub: 'cross-lang-user-uuid',
    role: 'admin',
    scopes: ['catalog:read', 'catalog:admin']
}, privateKey);

console.log(JSON.stringify({
    publicKeyHex: pubKeyRaw.toString('hex'),
    token
}));
