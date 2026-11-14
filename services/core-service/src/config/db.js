const { Pool } = require('pg');

const DATABASE_URL = process.env.DATABASE_URL || 'postgres://core_admin:core_secure_password@payment-postgres:5432/cineverse_core';

const pool = new Pool({
    connectionString: DATABASE_URL,
    max: 15,
    idleTimeoutMillis: 30000,
    connectionTimeoutMillis: 5000
});

pool.on('error', (err) => {
    console.error('[Core DB] Unexpected error on idle client:', err.message);
});

module.exports = { pool };
