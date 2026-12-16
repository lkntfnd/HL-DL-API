//! News headlines and X posts gathered by the server.

use std::sync::Arc;

use axum::{extract::State, response::Response};
use hldl_core::{Millis, NewsCategory, NewsItem, NewsSource, XPost, XReason, XSort};
use serde::{Deserialize, Serialize};

use super::cached_view;
use crate::{
    app::AppState,
    error::{ApiResult, to_json},
    validate::{self, ApiQuery},
};

#[derive(Debug, Deserialize)]
pub struct NewsQuery {
    category: Option<String>,
    limit: Option<i64>,
    since: Option<i64>,
}

#[derive(Debug, Serialize)]
struct News {
    items: Vec<NewsItem>,
}

/// `GET /api/news?category=crypto|markets|all&limit=1..200&since=<ms>`: newest first.
pub async fn news(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<NewsQuery>,
) -> ApiResult<Response> {
    let category = validate::one_of(
        "category",
        q.category.as_deref(),
        None,
        &[
            ("all", None),
            ("crypto", Some(NewsCategory::Crypto)),
            ("markets", Some(NewsCategory::Markets)),
        ],
    )?;
    let limit = validate::int_in("limit", q.limit, 50, 1, 200)?;
    let since: Option<Millis> = q.since;
    let store = Arc::clone(&s.store);
    let key = format!(
        "news|{}|{limit}|{}",
        category.map_or("all", NewsCategory::label),
        since.map_or_else(String::new, |t| t.to_string())
    );
    cached_view(&s, key, move || {
        let items = store
            .news
            .read()
            .list(category, since, usize::try_from(limit).unwrap_or(50));
        to_json(&News { items })
    })
    .await
}

#[derive(Debug, Serialize)]
struct Sources {
    sources: Vec<NewsSource>,
}

/// `GET /api/news/sources`: configured feeds and their fetch state.
pub async fn sources(State(s): State<AppState>) -> ApiResult<Response> {
    let store = Arc::clone(&s.store);
    cached_view(&s, "news_sources".to_owned(), move || {
        to_json(&Sources {
            sources: store.news.read().sources(),
        })
    })
    .await
}

#[derive(Debug, Deserialize)]
pub struct XQuery {
    limit: Option<i64>,
    sort: Option<String>,
}

#[derive(Debug, Serialize)]
struct XPosts {
    enabled: bool,
    reason: Option<XReason>,
    items: Vec<XPost>,
}

/// `GET /api/x/posts?limit=1..100&sort=engagement|recent`.
pub async fn x_posts(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<XQuery>,
) -> ApiResult<Response> {
    let sort = validate::one_of(
        "sort",
        q.sort.as_deref(),
        XSort::Engagement,
        &[("engagement", XSort::Engagement), ("recent", XSort::Recent)],
    )?;
    let limit = validate::int_in("limit", q.limit, 50, 1, 100)?;
    let store = Arc::clone(&s.store);
    let key = format!(
        "x_posts|{}|{limit}",
        if sort == XSort::Recent {
            "recent"
        } else {
            "engagement"
        }
    );
    cached_view(&s, key, move || {
        let x = store.x.read();
        to_json(&XPosts {
            enabled: x.enabled,
            reason: x.reason,
            items: x.list(sort, usize::try_from(limit).unwrap_or(50)),
        })
    })
    .await
}
