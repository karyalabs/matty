# Matty on the web, for people who host their own copy
# (docs/self-hosting.md): the release's web files behind nginx, on port 8080.
# The build context is target/dist/web, which `scripts/web package` fills:
#
#   scripts/web build && scripts/web package 1.2.0
#   docker build -t matty-web target/dist/web
#
# Nothing runs while the image builds, so one machine builds it for every
# architecture.
FROM nginxinc/nginx-unprivileged:1.29-alpine
COPY nginx.conf /etc/nginx/conf.d/default.conf
COPY --chmod=755 config.sh /docker-entrypoint.d/50-matty-config.sh
COPY matty /usr/share/nginx/matty
