FROM ubuntu:24.04
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libfontconfig1 libfreetype6 libpng16-16t64 \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -o 10001 -g 10001 /app /app/maps /app/backgrounds /app/logs \
    && touch /app/.env
WORKDIR /app
COPY target/release/bathbot-twilight /usr/local/bin/bathbot-twilight
COPY bathbot-cards/assets /app/card-assets
COPY deploy/website /app/website
ENV ASSETS_PATH=/app/card-assets BG_PATH=/app/backgrounds WEBSITE_PATH=/app/website \
    SERVER_PORT=27272 BATHBOT_AUTO_MIGRATE=1
USER 10001:10001
EXPOSE 27272
ENTRYPOINT ["/usr/local/bin/bathbot-twilight"]
