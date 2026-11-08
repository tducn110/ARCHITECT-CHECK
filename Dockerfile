FROM node:22-alpine

WORKDIR /app

RUN apk add --no-cache curl

COPY package*.json ./
RUN npm ci --omit=dev

COPY . .

EXPOSE 5000

ENV PORT=5000 \
    NODE_ENV=production \
    GATEWAY_URL=http://api-gateway:8090

HEALTHCHECK --interval=15s --timeout=5s --retries=3 \
  CMD curl -f http://localhost:5000/ || exit 1

CMD ["node", "server.js"]
