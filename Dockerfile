# tankobon: one image with everything it runs (docs/INSTALL.md).
#   podman build -t tankobon .
# Debian, not Alpine: the sidecar's libraries bring native code built for glibc.

# 1. The web UI (embedded into the binary).
FROM docker.io/library/node:22-trixie-slim AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
RUN npm run build

# 2. The binary.
FROM docker.io/library/rust:1-slim-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev make
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY --from=web /src/web/dist web/dist
RUN cargo build --release --locked -p tankobon && cp target/release/tankobon /tankobon

# 3. The extension sidecar, and a Java with only what it needs. Extensions read dates in many languages: localedata.
FROM docker.io/library/eclipse-temurin:25-jdk AS bridge
WORKDIR /src/bridge
COPY bridge/ ./
RUN ./gradlew --no-daemon dist && mv build/bridge /bridge
RUN "$JAVA_HOME/bin/jlink" --output /java --strip-debug --no-header-files --no-man-pages --compress zip-6 \
      --add-modules java.base,java.desktop,java.logging,java.management,java.naming,java.net.http,java.prefs,java.scripting,java.security.jgss,java.sql,java.xml,jdk.charsets,jdk.crypto.ec,jdk.localedata,jdk.unsupported,jdk.zipfs

# 4. What it runs: cjxl, bsdtar and tesseract are for Prepare (docs/PREPARE.md), avifdec for AVIF covers.
FROM docker.io/library/debian:trixie-slim
LABEL org.opencontainers.image.title="tankobon" \
      org.opencontainers.image.description="A self-hosted manga server with a web reader" \
      org.opencontainers.image.licenses="AGPL-3.0-or-later"
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates tzdata libjxl-tools libavif-bin libarchive-tools tesseract-ocr tesseract-ocr-eng \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 1000 --no-create-home --shell /usr/sbin/nologin tankobon \
 && install -d -o 1000 -g 1000 /data /library
COPY --from=bridge /java /opt/java
COPY --from=bridge /bridge /opt/bridge
COPY --from=build /tankobon /usr/local/bin/tankobon
ENV TANKOBON_DATA=/data TANKOBON_LIBRARY=/library TANKOBON_BRIDGE=/opt/bridge TANKOBON_JAVA=/opt/java/bin/java
USER 1000:1000
VOLUME ["/data", "/library"]
EXPOSE 4567
HEALTHCHECK --interval=60s --timeout=5s CMD ["tankobon", "health"]
ENTRYPOINT ["tankobon"]
CMD ["serve", "--listen", "0.0.0.0:4567"]
