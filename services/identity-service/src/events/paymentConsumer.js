const amqp = require('amqplib');
const User = require('../models/userModel');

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

                    const user = await User.findById(userId);
                    if (user) {
                        const now = new Date();
                        const currentExpire = user.vipExpiresAt && user.vipExpiresAt > now ? user.vipExpiresAt : now;
                        const newExpire = new Date(currentExpire.getTime() + durationDays * 24 * 60 * 60 * 1000);

                        user.isVip = true;
                        user.vipExpiresAt = newExpire;
                        user.vipPlan = planName;
                        await user.save();
                        console.log(`[Identity Service] Đã nâng cấp VIP thành công cho User: ${user.username} đến ${newExpire.toISOString()}`);
                    }
                }

                channel.ack(msg);
            } catch (err) {
                console.error('[Identity Service] Lỗi khi xử lý message RabbitMQ:', err.message);
                // Từ chối và không requeue nếu JSON hỏng để tránh loop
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
