# Build from the repository root. This image is the container smoke target.
# It is not a claim that the image was executed on a machine without Docker.
FROM rust:1.100.1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY fixtures ./fixtures
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends git python3 python-is-python3 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --uid 10001 slopgate \
    && install -d -o slopgate -g slopgate /work
COPY --from=build /src/target/release/slopgate /usr/local/bin/slopgate
USER slopgate
WORKDIR /work
ENTRYPOINT ["slopgate"]
CMD ["--help"]
