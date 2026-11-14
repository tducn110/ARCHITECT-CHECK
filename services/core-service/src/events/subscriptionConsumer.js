const amqp = require('amqplib');
const { pool } = require('../config/db');

const RABBITMQ_URL = process.env.RABBITMQ_URL || 'amqp://rabbit_admin:rabbit_secure_password@rabbitmq:5672';
const EXCHANGE_NAME = 'cineverse.events';
const QUEUE_NAME = 'playback.subscription.queue';
const ROUTING_KEY = 'payment.subscription.*';

async function startSubscriptionConsumer() {
    try {
        const connection = await amqp.connect(RABBITMQ_URL);
        const channel = await connection.createChannel();

        await channel.assertExchange(EXCHANGE_NAME, 'topic', { durable: true });
        const q = await channel.assertQueue(QUEUE_NAME, { durable: true });
        await channel.bindQueue(q.queue, EXCHANGE_NAME, ROUTING_KEY);

        console.log(`[Core/Playback] Lắng nghe sự kiện VIP trên queue: ${QUEUE_NAME}`);

        channel.consume(q.queue, async (msg) => {
            if (!msg) return;

            try {
                const event = JSON.parse(msg.content.toString());
                if (event.eventType === 'payment.subscription.activated') {
                    const { userId, durationDays, planName } = event.payload;

                    const entRes = await pool.query('SELECT * FROM entitlements WHERE user_id = $1', [userId]);
                    const ent = entRes.rows[0];

                    const now = new Date();
                    const currentExpire = ent && ent.vip_expires_at && new Date(ent.vip_expires_at) > now
                        ? new Date(ent.vip_expires_at)
                        : now;
                    const newExpire = new Date(currentExpire.getTime() + durationDays * 24 * 60 * 60 * 1000);

                    await pool.query(
                        `INSERT INTO entitlements (user_id, is_vip, vip_expires_at, vip_plan, last_updated, updated_at)
                         VALUES ($1, TRUE, $2, $3, NOW(), NOW())
                         ON CONFLICT (user_id) DO UPDATE SET
                            is_vip = TRUE,
                            vip_expires_at = EXCLUDED.vip_expires_at,
                            vip_plan = EXCLUDED.vip_plan,
                            last_updated = NOW(),
                            updated_at = NOW()`,
                        [userId, newExpire, planName]
                    );

                    console.log(`[Core/Playback] Cập nhật Entitlement VIP thành công cho User: ${userId} đến ${newExpire.toISOString()}`);
                }

                channel.ack(msg);
            } catch (err) {
                console.error('[Core/Playback] Lỗi xử lý message RabbitMQ:', err.message);
                channel.nack(msg, false, false);
            }
        });

        connection.on('error', (err) => {
            console.error('[Core/Playback] Lỗi kết nối RabbitMQ:', err.message);
            setTimeout(startSubscriptionConsumer, 5000);
        });

        connection.on('close', () => {
            console.warn('[Core/Playback] Đóng kết nối RabbitMQ. Đang kết nối lại...');
            setTimeout(startSubscriptionConsumer, 5000);
        });

    } catch (error) {
        console.error('[Core/Playback] Không thể khởi động RabbitMQ Consumer:', error.message);
        setTimeout(startSubscriptionConsumer, 5000);
    }
}

module.exports = { startSubscriptionConsumer };
