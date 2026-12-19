use serde_json::{Value, json};
#[derive(Debug)]
pub struct ApiError {
    pub status: u16,
    pub code: &'static str,
}
pub type ApiResult<T> = Result<T, ApiError>;
impl ApiError {
    pub fn invalid() -> Self {
        Self {
            status: 400,
            code: "invalidRequest",
        }
    }
    pub fn unauthenticated() -> Self {
        Self {
            status: 401,
            code: "unauthenticated",
        }
    }
    pub fn forbidden() -> Self {
        Self {
            status: 403,
            code: "forbidden",
        }
    }
    pub fn not_found() -> Self {
        Self {
            status: 404,
            code: "notFound",
        }
    }
    pub fn conflict() -> Self {
        Self {
            status: 409,
            code: "conflict",
        }
    }
    pub fn unavailable() -> Self {
        Self {
            status: 503,
            code: "unavailable",
        }
    }
    pub fn body(&self) -> Value {
        json!({"error":{"code":self.code,"message":match self.code {"invalidRequest"=>"Invalid request","invalidData"=>"Invalid resource data","preconditionFailed"=>"Resource condition is missing or stale","unsupportedEdit"=>"Resource requires a supported editor or exact raw replacement","tooManyOccurrences"=>"Calendar window exceeds occurrence limit","unauthenticated"=>"Authentication required","forbidden"=>"Permission denied","notFound"=>"Resource not found","conflict"=>"Resource conflict","idempotencyConflict"=>"Idempotency key has different intent","tooLarge"=>"Request exceeds limit",_=>"Service unavailable"}}})
    }
}
impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        match error {
            sqlx::Error::RowNotFound => Self::not_found(),
            sqlx::Error::Database(ref e)
                if matches!(e.code().as_deref(), Some("23505" | "23503" | "23514")) =>
            {
                Self::conflict()
            }
            _ => Self::unavailable(),
        }
    }
}
impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code)
    }
}
impl std::error::Error for ApiError {}
