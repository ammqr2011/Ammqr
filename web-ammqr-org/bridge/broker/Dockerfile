# syntax=docker/dockerfile:1
#
# Bottle Session Broker container image.
# Talks to the host Docker Engine socket (/var/run/docker.sock) strictly via argv-array `docker` CLI
# calls to spawn & reap network-isolated (`--network none`) disposable `ammqr-bottle-session:latest` containers.
FROM node:22-alpine

RUN apk add --no-cache docker-cli tini

WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci --omit=dev && npm cache clean --force

COPY src ./src

ENV NODE_ENV=production \
    BRIDGE_HOST=0.0.0.0 \
    BRIDGE_PORT=4490 \
    BRIDGE_SESSION_IMAGE=ammqr-bottle-session:latest

EXPOSE 4490

HEALTHCHECK --interval=10s --timeout=4s --start-period=5s --retries=3 \
  CMD wget -qO- http://127.0.0.1:4490/healthz >/dev/null 2>&1 || exit 1

ENTRYPOINT ["/sbin/tini", "--"]
CMD ["node", "src/index.mjs"]
