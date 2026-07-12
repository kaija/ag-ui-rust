FROM rust:1 AS build
WORKDIR /app
COPY . .
RUN cargo build --release -p agentic-chat

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=build /app/target/release/agentic-chat /usr/local/bin/agentic-chat
EXPOSE 8000
CMD ["agentic-chat"]
