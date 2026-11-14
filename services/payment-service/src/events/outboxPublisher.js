const amqp = require('amqplib');
const { pool } = require('../config/db');

const RABBITMQ_URL = process.env.RABBITMQ_URL || 'amqp://rabbit_admin:rabbit_secure_password@rabbitmq:5672';
const EXCHANGE_NAME = 'cineverse.events';

let channel = null;
let isFlushing = false;

async function initRabbitMQ() {
    try {
        const connection = await amqp.connect(RABBITMQ_URL);
        channel = await connection.createChannel();
        await channel.assertExchange(EXCHANGE_NAME, 'topic', { durable: true });
        console.log('[Payment Service] Đã kết nối RabbitMQ Exchange thành công:', EXCHANGE_NAME);

        connection.on('error', (err) => {
            console.error('[Payment Service] Lỗi RabbitMQ:', err.message);
            channel = null;
            setTimeout(initRabbitMQ, 5000);
        });

        connection.on('close', () => {
            console.warn('[Payment Service] Đóng kết nối RabbitMQ. Kết nối lại...');
            channel = null;
            setTimeout(initRabbitMQ, 5000);
        });
    } catch (err) {
        console.error('[Payment Service] Lỗi kết nối RabbitMQ:', err.message);
        setTimeout(initRabbitMQ, 5000);
    }
}

async function flushOutbox() {
    if (!channel || isFlushing) return;
    isFlushing = true;

    try {
        const result = await pool.query(`
            SELECT id, event_id, event_type, aggregate_id, payload
            FROM outbox_events
            WHERE status = 'pending'
            ORDER BY id ASC
            LIMIT 20
        `);

        for (const row of result.rows) {
            const routingKey = row.event_type; // VD: payment.subscription.activated
            const message = {
                eventId: row.event_id,
                eventType: row.event_type,
                aggregateId: row.aggregate_id,
                timestamp: new Date().toISOString(),
                version: '1.0',
                payload: row.payload
            };

            const published = channel.publish(
                EXCHANGE_NAME,
                routingKey,
                Buffer.from(JSON.stringify(message)),
                { persistent: true, contentType: 'application/json' }
            );

            if (published) {
                await pool.query(`
                    UPDATE outbox_events
                    SET status = 'published', published_at = CURRENT_TIMESTAMP
                    WHERE id = $1
                `, [row.id]);
                console.log(`[Payment Service] [Outbox] Đã phát hành event: ${row.event_type} (${row.event_id})`);
            }
        }
    } catch (err) {
        console.error('[Payment Service] [Outbox] Lỗi đẩy event ra RabbitMQ:', err.message);
    } finally {
        isFlushing = false;
    }
}

function startOutboxWorker() {
    initRabbitMQ();
    // Chạy định kỳ mỗi 2 giây quét outbox
    setInterval(flushOutbox, 2000);
}

module.exports = { startOutboxWorker, triggerOutboxFlush: flushOutbox };
