# Demo Axum App With Tracing + OpenTelemetry

This project is a small Axum API demonstrating:

- Structured logging with `tracing`
- Request-level spans from `tower-http::TraceLayer`
- OpenTelemetry OTLP trace export
- Correlated request IDs (`x-request-id`) propagated in responses

## Endpoints

- `GET /health`
- `GET /users/{id}`
- `POST /users` with JSON body `{ "name": "Alice" }`

The `GET /users/404` path intentionally returns a 404 to demonstrate error visibility.

## Run Jaeger Locally

```bash
docker compose up -d
```

Jaeger UI: <http://localhost:16686>

## Run The App

```bash
cp .env.example .env
set -a; source .env; set +a
cargo run
# Or
OTEL_EXPORTER_OTLP_HEADERS='authorization=<your auth token>' cargo run
```

The app listens on `http://127.0.0.1:3000`.

## Generate Demo Traffic

```bash
curl -i http://127.0.0.1:3000/health
curl -i http://127.0.0.1:3000/users/1
curl -i http://127.0.0.1:3000/users/404
curl -i http://127.0.0.1:3000/users \
  -H 'content-type: application/json' \
  -d '{"name":"Taylor"}'
```

## What To Verify

1. App logs include request metadata, latency, and OpenTelemetry `trace_id`/`span_id`.
2. Jaeger shows traces for each request, including child spans like `simulate_db_lookup`.
3. Success and failure requests are visible in both logs and traces.

## Tests

```bash
cargo test
```
