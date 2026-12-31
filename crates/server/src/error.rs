use axum::{
    Json,
    extract::rejection::JsonRejection,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("нужно войти")]
    Unauthorized,
    #[error("неверный пароль")]
    WrongPassword,
    #[error("{0}")]
    WrongLogin(&'static str),
    #[error("доступ ещё не выдан: администратор должен назначить роль")]
    NoAccess,
    #[error("{0}")]
    Forbidden(&'static str),
    /// Человек известен, но ему сейчас нельзя: `message` — причина, её он увидит на отдельном экране.
    #[error("{message}")]
    Closed { code: &'static str, message: String },
    #[error("запрос пришёл с чужого сайта")]
    BadOrigin,
    #[error("не найдено")]
    NotFound,
    /// То же, что «не найдено», но с объяснением.
    #[error("{0}")]
    Missing(&'static str),
    #[error("{0}")]
    BadRequest(String),
    /// Ошибка в одном поле формы: `field` — путь к нему, «playback.crf».
    #[error("{message}")]
    Field { field: String, message: String },
    #[error("{message}")]
    Conflict { code: &'static str, message: String },
    /// DalyHub: адрес и код вводит человек, а не дозвались — сам Хаб.
    #[error("{message}")]
    Hub { status: StatusCode, code: &'static str, message: &'static str },
    /// Кончился предел человека. `details` ложатся рядом с кодом: что уже играет, когда можно снова.
    #[error("{message}")]
    Limit { code: &'static str, message: String, details: serde_json::Value },
    /// Просмотр закончили за человека: открывать его заново незачем.
    #[error("{message}")]
    Stopped { code: &'static str, message: String },
    #[error("слишком много попыток, попробуйте через минуту")]
    TooManyRequests,
    /// Внешний сервис или занятый ресурс: стоит повторить позже.
    #[error("{0}")]
    Unavailable(String),
    /// Раздача отвечает, но медленно: то, что уже скачано, не пропало, и просить стоит снова. `details` — как она идёт.
    #[error("{message}")]
    Slow { message: String, details: serde_json::Value },
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

pub type AppResult<T> = Result<T, AppError>;

pub fn bad(msg: impl Into<String>) -> AppError {
    AppError::BadRequest(msg.into())
}
pub fn field(field: impl Into<String>, message: impl Into<String>) -> AppError {
    AppError::Field { field: field.into(), message: message.into() }
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::RowNotFound => Self::NotFound,
            e => Self::Internal(e.into()),
        }
    }
}
impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::NotFound { Self::NotFound } else { Self::Internal(e.into()) }
    }
}
impl From<getrandom::Error> for AppError {
    fn from(e: getrandom::Error) -> Self {
        Self::Internal(anyhow::anyhow!("system random generator failed: {e}"))
    }
}
impl From<JsonRejection> for AppError {
    fn from(r: JsonRejection) -> Self {
        Self::BadRequest(format!("неверный JSON: {}", r.body_text()))
    }
}

impl AppError {
    fn kind(&self) -> (StatusCode, &'static str) {
        match self {
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            Self::WrongPassword => (StatusCode::UNAUTHORIZED, "wrong_password"),
            Self::WrongLogin(_) => (StatusCode::UNAUTHORIZED, "wrong_login"),
            Self::NoAccess => (StatusCode::FORBIDDEN, "no_access"),
            Self::Forbidden(_) => (StatusCode::FORBIDDEN, "forbidden"),
            Self::BadOrigin => (StatusCode::FORBIDDEN, "bad_origin"),
            Self::Closed { code, .. } => (StatusCode::FORBIDDEN, *code),
            Self::NotFound | Self::Missing(_) => (StatusCode::NOT_FOUND, "not_found"),
            Self::BadRequest(_) | Self::Field { .. } => (StatusCode::BAD_REQUEST, "bad_request"),
            Self::Conflict { code, .. } | Self::Limit { code, .. } => (StatusCode::CONFLICT, *code),
            Self::Hub { status, code, .. } => (*status, *code),
            Self::Stopped { code, .. } => (StatusCode::GONE, *code),
            Self::TooManyRequests => (StatusCode::TOO_MANY_REQUESTS, "too_many_requests"),
            Self::Unavailable(_) => (StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
            Self::Slow { .. } => (StatusCode::SERVICE_UNAVAILABLE, "torrent_slow"),
            Self::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        }
    }
    /// Код для клиента — тот же, что в ответе.
    pub fn code(&self) -> &'static str {
        self.kind().1
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code) = self.kind();
        let message = if status == StatusCode::INTERNAL_SERVER_ERROR {
            tracing::error!(error = ?self, "internal error");
            "внутренняя ошибка сервера".to_string()
        } else {
            self.to_string()
        };
        let mut error = json!({"code": code, "message": message});
        match self {
            Self::Field { field, .. } => error["field"] = field.into(),
            Self::Limit { details, .. } | Self::Slow { details, .. } => crate::auth::merge(&mut error, details),
            _ => {}
        }
        (status, axum::Json(json!({"error": error}))).into_response()
    }
}

/// `Json` с нашим форматом ошибок.
pub struct Body<T>(pub T);
impl<S: Send + Sync, T: serde::de::DeserializeOwned> axum::extract::FromRequest<S> for Body<T> {
    type Rejection = AppError;
    async fn from_request(req: axum::extract::Request, st: &S) -> Result<Self, AppError> {
        let Json(v) = Json::<T>::from_request(req, st).await?;
        Ok(Self(v))
    }
}
