const amqp = require('amqplib');
const Entitlement = require('../models/entitlementModel');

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

        console.log(`[Playback Service] Lắng nghe sự kiện subscription trên queue: ${QUEUE_NAME}`);

        channel.consume(q.queue, async (msg) => {
            if (!msg) return;

            try {
                const event = JSON.parse(msg.content.toString());
                console.log(`[Playback Service] Nhận event: ${event.eventType} cho Order: ${event.payload?.orderCode}`);

                if (event.eventType === 'payment.subscription.activated') {
                    const { userId, durationDays, planName } = event.payload;

                    const now = new Date();
                    let ent = await Entitlement.findOne({ userId });
                    const currentExpire = ent && ent.vipExpiresAt && ent.vipExpiresAt > now ? ent.vipExpiresAt : now;
                    const newExpire = new Date(currentExpire.getTime() + durationDays * 24 * 60 * 60 * 1000);

                    await Entitlement.findOneAndUpdate(
                        { userId },
                        {
                            userId,
                            isVip: true,
                            vipExpiresAt: newExpire,
                            vipPlan: planName,
                            lastUpdated: new Date()
                        },
                        { upsert: true, new: true }
                    );
                    console.log(`[Playback Service] Đã kích hoạt Entitlement VIP cho User ${userId} đến ${newExpire.toISOString()}`);
                } else if (event.eventType === 'payment.subscription.expired') {
                    const { userId } = event.payload;
                    await Entitlement.findOneAndUpdate(
                        { userId },
                        { isVip: false, vipExpiresAt: new Date(), lastUpdated: new Date() }
                    );
                    console.log(`[Playback Service] Entitlement VIP hết hạn cho User ${userId}`);
                }

                channel.ack(msg);
            } catch (err) {
                console.error('[Playback Service] Lỗi xử lý message RabbitMQ:', err.message);
                channel.nack(msg, false, false);
            }
        });

        connection.on('error', (err) => {
            console.error('[Playback Service] Lỗi RabbitMQ connection:', err.message);
            setTimeout(startSubscriptionConsumer, 5000);
        });

        connection.on('close', () => {
            console.warn('[Playback Service] Đóng kết nối RabbitMQ. Kết nối lại sau 5s...');
            setTimeout(startSubscriptionConsumer, 5000);
        });
    } catch (error) {
        console.error('[Playback Service] Lỗi khởi động RabbitMQ Consumer:', error.message);
        setTimeout(startSubscriptionConsumer, 5000);
    }
}

module.exports = { startSubscriptionConsumer };
