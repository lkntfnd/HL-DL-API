//! `/api/notify/*`: Telegram and Discord channels and rule templates managed from the terminal.

use axum::{Extension, extract::State, http::StatusCode, response::Response};
use bytes::Bytes;
use hldl_alerts::{
    Secret,
    ui::{
        self, DiscoverError, FieldError, UiChannel, UiDiscord, UiRule, UiSettings, UiTelegram,
        UiView,
    },
};
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};

use crate::{
    app::AppState,
    auth::{Identity, Role},
    error::{ApiError, ApiResult, json_response, to_json},
    notify::Notify,
};

#[derive(Debug, Serialize)]
struct ConfigBody {
    editable: bool,
    reason: Option<&'static str>,
    #[serde(flatten)]
    view: UiView,
}

fn reason(s: &AppState, role: Role) -> Option<&'static str> {
    if role != Role::Admin {
        Some("admin_required")
    } else if s.notify.as_ref().is_none_or(|n| n.load_error().is_some()) {
        Some("persistence_required")
    } else {
        None
    }
}

fn config_response(s: &AppState, role: Role, settings: &UiSettings) -> ApiResult<Response> {
    let reason = reason(s, role);
    Ok(json_response(to_json(&ConfigBody {
        editable: reason.is_none(),
        reason,
        view: settings.view(),
    })?))
}

/// `GET /api/notify/config`: any key may read it; secrets appear as hints only.
pub async fn config(
    State(s): State<AppState>,
    Extension(role): Extension<Role>,
) -> ApiResult<Response> {
    let settings = s.notify.as_ref().map(Notify::settings).unwrap_or_default();
    config_response(&s, role, &settings)
}

/// Admin key, then `HLDL_DATA_DIR` with a usable `notify.json`, then the per-key rate limit.
fn gate(s: &AppState, id: &Identity, role: Role) -> ApiResult<Notify> {
    if role != Role::Admin {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "admin_required",
            "this endpoint needs an admin key (HLDL_ADMIN_KEY_HASHES)",
        ));
    }
    let Some(n) = s.notify.as_ref() else {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "persistence_required",
            "set HLDL_DATA_DIR to manage notifications from the terminal",
        ));
    };
    if n.load_error().is_some() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "persistence_required",
            "notify.json could not be loaded at startup and is left untouched; fix or remove it, then restart (see /api/status.json)",
        ));
    }
    n.check_rate(id)?;
    Ok(n.clone())
}

fn invalid(e: &FieldError) -> ApiError {
    ApiError::bad_request("invalid_param", e.to_string())
}

/// Bodies that may carry a secret are never quoted back, not even in a parse error.
fn body<T: DeserializeOwned>(bytes: &Bytes, shape: &'static str) -> ApiResult<T> {
    serde_json::from_slice(bytes)
        .map_err(|_| ApiError::bad_request("invalid_param", format!("body: expected {shape}")))
}

fn discover_error(e: DiscoverError) -> ApiError {
    match e {
        DiscoverError::Rejected => {
            ApiError::bad_request("invalid_param", "bot_token: Telegram rejected the token")
        }
        DiscoverError::WebhookActive => ApiError::new(
            StatusCode::CONFLICT,
            "telegram_webhook_active",
            e.to_string(),
        ),
        DiscoverError::Conflict => {
            ApiError::new(StatusCode::CONFLICT, "telegram_conflict", e.to_string())
        }
        DiscoverError::Timeout => ApiError::new(
            StatusCode::GATEWAY_TIMEOUT,
            "upstream_timeout",
            e.to_string(),
        ),
        DiscoverError::Upstream(_) => {
            tracing::warn!(error = %e, "telegram request failed");
            ApiError::new(StatusCode::BAD_GATEWAY, "upstream_error", e.to_string())
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TokenBody {
    bot_token: String,
}

/// `POST /api/notify/telegram/discover`: `getMe` and `getUpdates`; stores nothing.
pub async fn discover(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    Extension(role): Extension<Role>,
    bytes: Bytes,
) -> ApiResult<Response> {
    let n = gate(&s, &id, role)?;
    let b: TokenBody = body(&bytes, r#"{"bot_token": string}"#)?;
    ui::check_bot_token(&b.bot_token).map_err(|e| invalid(&e))?;
    let found = ui::discover(&Secret::new(b.bot_token), n.endpoints())
        .await
        .map_err(discover_error)?;
    Ok(json_response(to_json(&found)?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TelegramBody {
    #[serde(default)]
    bot_token: Option<String>,
    chat_id: String,
}

/// `PUT /api/notify/telegram`: a new token is checked with `getMe`; an omitted one keeps the stored token.
pub async fn put_telegram(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    Extension(role): Extension<Role>,
    bytes: Bytes,
) -> ApiResult<Response> {
    let n = gate(&s, &id, role)?;
    let b: TelegramBody = body(&bytes, r#"{"bot_token"?: string, "chat_id": string}"#)?;
    ui::check_chat_id(&b.chat_id).map_err(|e| invalid(&e))?;
    let fresh = match b.bot_token {
        None => None,
        Some(t) => {
            ui::check_bot_token(&t).map_err(|e| invalid(&e))?;
            let token = Secret::new(t);
            let username = ui::bot_username(&token, n.endpoints())
                .await
                .map_err(discover_error)?;
            Some((token, username))
        }
    };
    let chat_id = b.chat_id;
    let settings = n
        .update(move |cfg| {
            let (bot_token, bot_username) = match (fresh, cfg.telegram.take()) {
                (Some((token, name)), _) => (token, Some(name)),
                (None, Some(old)) => (old.bot_token, old.bot_username),
                (None, None) => {
                    return Err(ApiError::bad_request(
                        "invalid_param",
                        "bot_token: required while no Telegram bot is configured",
                    ));
                }
            };
            cfg.telegram = Some(UiTelegram {
                bot_token,
                chat_id,
                bot_username,
            });
            Ok(())
        })
        .await?;
    config_response(&s, role, &settings)
}

/// `Some(None)` for an explicit `null`, `None` when the key is absent.
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DiscordBody {
    #[serde(default)]
    webhook_url: Option<String>,
    #[serde(default, deserialize_with = "present")]
    mention_user_id: Option<Option<String>>,
}

/// `PUT /api/notify/discord`: an omitted field keeps the stored value; `mention_user_id: null` clears it.
pub async fn put_discord(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    Extension(role): Extension<Role>,
    bytes: Bytes,
) -> ApiResult<Response> {
    let n = gate(&s, &id, role)?;
    let b: DiscordBody = body(
        &bytes,
        r#"{"webhook_url"?: string, "mention_user_id"?: string | null}"#,
    )?;
    if let Some(u) = &b.webhook_url {
        ui::check_webhook_url(u).map_err(|e| invalid(&e))?;
    }
    if let Some(Some(m)) = &b.mention_user_id {
        ui::check_mention(m).map_err(|e| invalid(&e))?;
    }
    let settings = n
        .update(move |cfg| {
            let old = cfg.discord.take();
            let webhook_url = match (b.webhook_url, &old) {
                (Some(u), _) => Secret::new(u),
                (None, Some(o)) => o.webhook_url.clone(),
                (None, None) => {
                    return Err(ApiError::bad_request(
                        "invalid_param",
                        "webhook_url: required while Discord is not configured",
                    ));
                }
            };
            let mention_user_id = match b.mention_user_id {
                Some(m) => m,
                None => old.and_then(|o| o.mention_user_id),
            };
            cfg.discord = Some(UiDiscord {
                webhook_url,
                mention_user_id,
            });
            Ok(())
        })
        .await?;
    config_response(&s, role, &settings)
}

async fn remove(s: &AppState, id: &Identity, role: Role, ch: UiChannel) -> ApiResult<Response> {
    let n = gate(s, id, role)?;
    let settings = n
        .update(move |cfg| {
            match ch {
                UiChannel::Telegram => cfg.telegram = None,
                UiChannel::Discord => cfg.discord = None,
            }
            Ok(())
        })
        .await?;
    config_response(s, role, &settings)
}

/// `DELETE /api/notify/telegram`
pub async fn delete_telegram(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    Extension(role): Extension<Role>,
) -> ApiResult<Response> {
    remove(&s, &id, role, UiChannel::Telegram).await
}

/// `DELETE /api/notify/discord`
pub async fn delete_discord(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    Extension(role): Extension<Role>,
) -> ApiResult<Response> {
    remove(&s, &id, role, UiChannel::Discord).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RulesBody {
    rules: Vec<UiRule>,
}

/// `PUT /api/notify/rules`: replaces every rule template.
pub async fn put_rules(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    Extension(role): Extension<Role>,
    bytes: Bytes,
) -> ApiResult<Response> {
    let n = gate(&s, &id, role)?;
    // No secret in this body, so the parser's message (field and position) is shown.
    let b: RulesBody = serde_json::from_slice(&bytes)
        .map_err(|e| ApiError::bad_request("invalid_param", format!("body: {e}")))?;
    ui::check_rules(&b.rules).map_err(|e| invalid(&e))?;
    let settings = n
        .update(move |cfg| {
            cfg.rules = b.rules;
            Ok(())
        })
        .await?;
    config_response(&s, role, &settings)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TestBody {
    channel: UiChannel,
}

#[derive(Debug, Serialize)]
struct TestResult {
    delivered: bool,
    error: Option<String>,
}

/// `POST /api/notify/test`: one message to a configured channel, no retry.
pub async fn test(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    Extension(role): Extension<Role>,
    bytes: Bytes,
) -> ApiResult<Response> {
    let n = gate(&s, &id, role)?;
    let b: TestBody = body(&bytes, r#"{"channel": "telegram" | "discord"}"#)?;
    let result = ui::send_test(&n.settings(), b.channel, n.endpoints())
        .await
        .map_err(|e| ApiError::new(StatusCode::CONFLICT, "not_configured", e.to_string()))?;
    let out = match result {
        Ok(()) => TestResult {
            delivered: true,
            error: None,
        },
        Err(reason) => {
            tracing::warn!(channel = b.channel.as_str(), error = %reason, "test notification failed");
            TestResult {
                delivered: false,
                error: Some(reason),
            }
        }
    };
    Ok(json_response(to_json(&out)?))
}
