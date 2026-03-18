use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderName, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use opentelemetry::trace::TraceContextExt;
use serde::{Deserialize, Serialize};
use tower_http::{
    classify::ServerErrorsFailureClass,
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    trace::TraceLayer,
};
use tracing::{Instrument, Span, field::Empty, instrument};
use tracing_opentelemetry::OpenTelemetrySpanExt;

pub fn app_router() -> Router {
    let request_id_header = HeaderName::from_static("x-request-id");

    Router::new()
        .route("/health", get(health))
        .route("/users/{id}", get(get_user))
        .route("/users", post(create_user))
        .with_state(AppState::default())
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|request: &Request<_>| {
                    tracing::info_span!(
                        "http_request",
                        method = %request.method(),
                        uri = %request.uri(),
                        user_agent = ?request.headers().get(axum::http::header::USER_AGENT),
                        request_id = ?request.headers().get("x-request-id"),
                        status_code = Empty,
                        trace_id = Empty,
                        span_id = Empty,
                    )
                })
                .on_request(|_request: &Request<_>, span: &Span| {
                    record_otel_ids(span);
                    tracing::info!(parent: span, "request_started");
                })
                .on_response(
                    |response: &axum::http::Response<_>, latency: Duration, span: &Span| {
                        span.record("status_code", response.status().as_u16());
                        record_otel_ids(span);
                        tracing::info!(
                            parent: span,
                            status_code = response.status().as_u16(),
                            latency_ms = latency.as_millis() as u64,
                            "request_finished"
                        );
                    },
                )
                .on_failure(
                    |failure: ServerErrorsFailureClass, latency: Duration, span: &Span| {
                        record_otel_ids(span);
                        tracing::error!(
                            parent: span,
                            failure = ?failure,
                            latency_ms = latency.as_millis() as u64,
                            "request_failed"
                        );
                    },
                ),
        )
        .layer(PropagateRequestIdLayer::new(request_id_header.clone()))
        .layer(SetRequestIdLayer::new(request_id_header, MakeRequestUuid))
}

fn record_otel_ids(span: &Span) {
    let context = span.context();
    let current_span = context.span();
    let span_context = current_span.span_context();

    if span_context.is_valid() {
        span.record("trace_id", tracing::field::display(span_context.trace_id()));
        span.record("span_id", tracing::field::display(span_context.span_id()));
    }
}

#[derive(Clone, Default)]
struct AppState {
    next_user_id: Arc<AtomicU64>,
}

impl AppState {
    #[instrument(skip(self))]
    async fn fetch_user(&self, id: u64) -> Result<UserResponse, AppError> {
        tokio::time::sleep(Duration::from_millis(40))
            .instrument(tracing::info_span!("simulate_db_lookup", user_id = id))
            .await;

        if id == 404 {
            tracing::error!("oof");
            return Err(AppError::NotFound(id));
        }

        Ok(UserResponse {
            id,
            name: format!("user-{id}"),
        })
    }

    #[instrument(skip(self))]
    async fn create_user(&self, name: String) -> Result<UserResponse, AppError> {
        tokio::time::sleep(Duration::from_millis(30))
            .instrument(tracing::info_span!("simulate_db_insert"))
            .await;

        let id = self.next_user_id.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(UserResponse { id, name })
    }
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
}

#[derive(Debug, Deserialize)]
struct CreateUserRequest {
    name: String,
}

#[derive(Debug, Serialize)]
struct UserResponse {
    id: u64,
    name: String,
}

#[derive(Debug, Serialize)]
struct ErrorResponse {
    message: String,
}

#[derive(Debug)]
enum AppError {
    BadRequest(String),
    NotFound(u64),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        match self {
            AppError::BadRequest(message) => {
                (StatusCode::BAD_REQUEST, Json(ErrorResponse { message })).into_response()
            }
            AppError::NotFound(id) => (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse {
                    message: format!("user {id} not found"),
                }),
            )
                .into_response(),
        }
    }
}

#[instrument]
async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

#[instrument(skip(state))]
async fn get_user(
    Path(id): Path<u64>,
    State(state): State<AppState>,
) -> Result<Json<UserResponse>, AppError> {
    tracing::info!(user_id = id, "fetching user");
    let user = state.fetch_user(id).await?;
    Ok(Json(user))
}

#[instrument(skip(state, payload))]
async fn create_user(
    State(state): State<AppState>,
    Json(payload): Json<CreateUserRequest>,
) -> Result<(StatusCode, Json<UserResponse>), AppError> {
    let name = payload.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("name must not be empty".to_string()));
    }

    tracing::info!(name = %name, "creating user");
    let created_user = state.create_user(name.to_owned()).await?;
    Ok((StatusCode::CREATED, Json(created_user)))
}

#[cfg(test)]
mod tests {
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use tower::util::ServiceExt;

    use super::app_router;

    #[tokio::test]
    async fn health_endpoint_returns_ok() {
        let app = app_router();
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }
}
