FROM rust:1.98.1-bookworm AS build
WORKDIR /work
COPY Cargo.toml Cargo.lock ./
COPY cli/Cargo.toml cli/Cargo.toml
RUN mkdir src && touch src/lib.rs && cargo fetch --locked
COPY src/ src/
COPY cli/src/ cli/src/
RUN cargo build --release --offline --locked -p motor-gestion-cli

FROM rust:1.98.1-bookworm
COPY --from=build /work/target/release/motor-gestion /usr/local/bin/motor-gestion
COPY --from=build /work/target/release/deps/ /opt/motor/deps/
COPY --from=build /work/target/release/libmotor_gestion_cli.rlib /opt/motor/
ENTRYPOINT ["/usr/local/bin/motor-gestion"]
