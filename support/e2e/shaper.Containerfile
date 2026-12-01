# tc for make e2e-throttle and e2e-dynamic (compose.yml's shaper), in MediaMTX's network namespace.
FROM docker.io/library/alpine:3.20
RUN apk add --no-cache iproute2
