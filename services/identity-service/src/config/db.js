const { Pool } = require('pg');

const DATABASE_URL = process.env.DATABASE_URL || 'postgres://identity_admin:identity_secure_password@payment-postgres:5432/cineverse_identity';

const pool = new Pool({
    connectionString: DATABASE_URL,
    max: 10,
    idleTimeoutMillis: 30000,
    connectionTimeoutMillis: 5000
});

pool.on('error', (err) => {
    console.error('[Identity DB] Unexpected error on idle client:', err.message);
});

module.exports = { pool };
