# syntax=docker/dockerfile:1
# Image d'Esquisse : le binaire, Git et Hugo (pour l'aperçu).
# Construire : docker build -t esquisse .   Essayer : scripts/essai-image.sh

# --- 1. Compilation ---------------------------------------------------------
FROM rust:1.99-slim-trixie AS build
WORKDIR /src

# Dépendances d'abord, dans une couche à part : elles ne sont recompilées
# que si Cargo.toml ou Cargo.lock changent.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src \
 && echo 'fn main() {}' > src/main.rs \
 && touch src/lib.rs \
 && cargo build --release --locked --no-default-features \
 && rm -rf src

# Puis Esquisse (sources, gabarits et fichiers embarqués dans le binaire).
COPY src src
COPY templates templates
COPY static static
RUN touch src/main.rs src/lib.rs \
 && cargo build --release --locked --no-default-features \
 && strip target/release/esquisse

# --- 2. Image finale --------------------------------------------------------
FROM debian:trixie-slim

# Même version que le build du site (Dockerfile du site photo) : l'aperçu
# montre ce que le site publiera.
ARG HUGO_VERSION=0.170.0
# Empreinte SHA-256 officielle (hugo_<version>_checksums.txt), amd64 seulement
ARG HUGO_SHA256=0930754ec22ad2dd1a252f8c31a5e57faccc9d15f1c3d381ddafcb96eeb8aef0

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      git openssh-client ca-certificates tzdata curl \
 && file="hugo_extended_${HUGO_VERSION}_linux-amd64.tar.gz" \
 && curl -fsSL -o /tmp/hugo.tgz "https://github.com/gohugoio/hugo/releases/download/v${HUGO_VERSION}/${file}" \
 && echo "${HUGO_SHA256}  /tmp/hugo.tgz" | sha256sum -c - \
 && tar -xzf /tmp/hugo.tgz -C /usr/local/bin hugo \
 && rm /tmp/hugo.tgz \
 && apt-get purge -y curl && apt-get autoremove -y \
 && rm -rf /var/lib/apt/lists/* \
 && hugo version

# Clés publiques de GitHub (api.github.com/meta) : pas de confiance au
# premier contact. Autre forge : variable GIT_SSH_KNOWN_HOSTS.
COPY docker/github_known_hosts /etc/ssh/ssh_known_hosts
COPY --from=build /src/target/release/esquisse /usr/local/bin/esquisse

RUN useradd --uid 1000 --home-dir /data --no-create-home --shell /usr/sbin/nologin esquisse \
 && mkdir /data && chown esquisse:esquisse /data
USER esquisse
WORKDIR /data
VOLUME /data

ENV DATA_DIR=/data \
    HOME=/data \
    CMS_LISTEN=0.0.0.0:8080 \
    TZ=Europe/Paris
EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=60s CMD ["esquisse", "health"]
ENTRYPOINT ["esquisse"]
CMD ["serve"]
