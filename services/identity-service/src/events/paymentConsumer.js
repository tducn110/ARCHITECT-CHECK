const amqp = require('amqplib');
const { pool } = require('../config/db');

const RABBITMQ_URL = process.env.RABBITMQ_URL || 'amqp://rabbit_admin:rabbit_secure_password@rabbitmq:5672';
const EXCHANGE_NAME = 'cineverse.events';
const QUEUE_NAME = 'identity.subscription.queue';
const ROUTING_KEY = 'payment.subscription.*';

async function startPaymentConsumer() {
    try {
        const connection = await amqp.connect(RABBITMQ_URL);
        const channel = await connection.createChannel();

        await channel.assertExchange(EXCHANGE_NAME, 'topic', { durable: true });
        const q = await channel.assertQueue(QUEUE_NAME, { durable: true });
        await channel.bindQueue(q.queue, EXCHANGE_NAME, ROUTING_KEY);

        console.log(`[Identity Service] Lắng nghe sự kiện thanh toán trên queue: ${QUEUE_NAME}`);

        channel.consume(q.queue, async (msg) => {
            if (!msg) return;

            try {
                const event = JSON.parse(msg.content.toString());
                console.log(`[Identity Service] Nhận event: ${event.eventType} cho Order: ${event.payload?.orderCode}`);

                if (event.eventType === 'payment.subscription.activated') {
                    const { userId, durationDays, planName } = event.payload;

                    const userRes = await pool.query('SELECT id, is_vip, vip_expires_at, username FROM users WHERE id = $1', [userId]);
                    if (userRes.rows.length > 0) {
                        const user = userRes.rows[0];
                        const now = new Date();
                        const currentExpire = user.vip_expires_at && new Date(user.vip_expires_at) > now
                            ? new Date(user.vip_expires_at)
                            : now;
                        const newExpire = new Date(currentExpire.getTime() + durationDays * 24 * 60 * 60 * 1000);

                        await pool.query(
                            'UPDATE users SET is_vip = TRUE, vip_expires_at = $1, vip_plan = $2, updated_at = NOW() WHERE id = $3',
                            [newExpire, planName, userId]
                        );
                        console.log(`[Identity Service] Đã nâng cấp VIP thành công cho User: ${user.username} đến ${newExpire.toISOString()}`);
                    }
                }

                channel.ack(msg);
            } catch (err) {
                console.error('[Identity Service] Lỗi khi xử lý message RabbitMQ:', err.message);
                channel.nack(msg, false, false);
            }
        });

        connection.on('error', (err) => {
            console.error('[Identity Service] Lỗi kết nối RabbitMQ:', err.message);
            setTimeout(startPaymentConsumer, 5000);
        });

        connection.on('close', () => {
            console.warn('[Identity Service] Đóng kết nối RabbitMQ. Đang kết nối lại...');
            setTimeout(startPaymentConsumer, 5000);
        });

    } catch (error) {
        console.error('[Identity Service] Không thể khởi động RabbitMQ Consumer:', error.message);
        setTimeout(startPaymentConsumer, 5000);
    }
}

module.exports = { startPaymentConsumer };
