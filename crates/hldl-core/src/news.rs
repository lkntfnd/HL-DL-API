//! News headlines from RSS and Atom feeds, and high-engagement X posts: bounded, newest first, deduplicated.

use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

use serde::{Deserialize, Serialize};

use crate::Millis;

const HOUR: Millis = 60 * 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NewsCategory {
    Crypto,
    Markets,
}

impl NewsCategory {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Crypto => "crypto",
            Self::Markets => "markets",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NewsItem {
    pub id: Arc<str>,
    pub source: Arc<str>,
    pub category: NewsCategory,
    pub title: Arc<str>,
    pub url: Arc<str>,
    pub published: Millis,
    pub summary: Option<Arc<str>>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NewsSource {
    pub name: Arc<str>,
    pub category: NewsCategory,
    pub ok: bool,
    pub last_fetch: Option<Millis>,
    pub items: usize,
}

#[derive(Debug)]
pub struct NewsStore {
    retention_ms: Millis,
    max_items: usize,
    /// Newest `published` first.
    items: VecDeque<NewsItem>,
    sources: Vec<NewsSource>,
}

impl Default for NewsStore {
    fn default() -> Self {
        Self::new(72 * HOUR, 2_000)
    }
}

impl NewsStore {
    #[must_use]
    pub fn new(retention_ms: Millis, max_items: usize) -> Self {
        Self {
            retention_ms,
            max_items: max_items.max(1),
            items: VecDeque::new(),
            sources: Vec::new(),
        }
    }

    pub fn register_source(&mut self, name: &str, category: NewsCategory) {
        if self.sources.iter().all(|s| &*s.name != name) {
            self.sources.push(NewsSource {
                name: Arc::from(name),
                category,
                ok: false,
                last_fetch: None,
                items: 0,
            });
        }
    }

    pub fn record_fetch(&mut self, name: &str, ok: bool, now: Millis) {
        if let Some(s) = self.sources.iter_mut().find(|s| &*s.name == name) {
            s.ok = ok;
            if ok {
                s.last_fetch = Some(now);
            }
        }
    }

    /// `false` for a URL already held, or an item older than retention or than every item of a full store.
    pub fn insert(&mut self, item: NewsItem, now: Millis) -> bool {
        if item.published < now - self.retention_ms || self.items.iter().any(|i| i.url == item.url)
        {
            return false;
        }
        let full = self.items.len() >= self.max_items;
        if full
            && self
                .items
                .back()
                .is_some_and(|oldest| item.published <= oldest.published)
        {
            return false;
        }
        if full {
            self.items.pop_back();
        }
        let at = self
            .items
            .partition_point(|i| i.published >= item.published);
        self.items.insert(at, item);
        true
    }

    pub fn prune(&mut self, now: Millis) {
        let cutoff = now - self.retention_ms;
        while self.items.back().is_some_and(|i| i.published < cutoff) {
            self.items.pop_back();
        }
    }

    /// Newest first.
    #[must_use]
    pub fn list(
        &self,
        category: Option<NewsCategory>,
        since: Option<Millis>,
        limit: usize,
    ) -> Vec<NewsItem> {
        self.items
            .iter()
            .take_while(|i| since.is_none_or(|s| i.published >= s))
            .filter(|i| category.is_none_or(|c| i.category == c))
            .take(limit)
            .cloned()
            .collect()
    }

    #[must_use]
    pub fn sources(&self) -> Vec<NewsSource> {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for i in &self.items {
            *counts.entry(&i.source).or_default() += 1;
        }
        self.sources
            .iter()
            .map(|s| NewsSource {
                items: counts.get(&*s.name).copied().unwrap_or(0),
                ..s.clone()
            })
            .collect()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct XPost {
    pub id: Arc<str>,
    pub author: Arc<str>,
    pub handle: Arc<str>,
    pub text: Arc<str>,
    pub url: Arc<str>,
    pub created: Millis,
    pub likes: u64,
    pub reposts: u64,
    pub replies: u64,
    pub quotes: u64,
    pub views: Option<u64>,
    pub engagement: u64,
}

impl XPost {
    /// Likes, reposts, replies and quotes, plus one per 100 views.
    #[must_use]
    pub fn score(likes: u64, reposts: u64, replies: u64, quotes: u64, views: Option<u64>) -> u64 {
        likes
            .saturating_add(reposts)
            .saturating_add(replies)
            .saturating_add(quotes)
            .saturating_add(views.unwrap_or(0) / 100)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum XReason {
    NoToken,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XSort {
    Engagement,
    Recent,
}

#[derive(Debug)]
pub struct XFeed {
    pub enabled: bool,
    pub reason: Option<XReason>,
    retention_ms: Millis,
    max_posts: usize,
    posts: HashMap<Arc<str>, XPost>,
}

impl Default for XFeed {
    fn default() -> Self {
        Self::new(24 * HOUR, 500)
    }
}

impl XFeed {
    #[must_use]
    pub fn new(retention_ms: Millis, max_posts: usize) -> Self {
        Self {
            enabled: false,
            reason: Some(XReason::NoToken),
            retention_ms,
            max_posts: max_posts.max(1),
            posts: HashMap::new(),
        }
    }

    /// Updates the metrics of a known post; `true` when the post is new and kept.
    pub fn upsert(&mut self, post: XPost, now: Millis) -> bool {
        if post.created < now - self.retention_ms {
            return false;
        }
        if let Some(p) = self.posts.get_mut(&post.id) {
            *p = post;
            return false;
        }
        if self.posts.len() >= self.max_posts {
            let weakest = self
                .posts
                .values()
                .min_by(|a, b| {
                    a.engagement
                        .cmp(&b.engagement)
                        .then(a.created.cmp(&b.created))
                })
                .map(|p| (Arc::clone(&p.id), p.engagement, p.created));
            match weakest {
                Some((id, e, c)) if (e, c) < (post.engagement, post.created) => {
                    self.posts.remove(&id);
                }
                _ => return false,
            }
        }
        self.posts.insert(Arc::clone(&post.id), post);
        true
    }

    pub fn prune(&mut self, now: Millis) {
        let cutoff = now - self.retention_ms;
        self.posts.retain(|_, p| p.created >= cutoff);
    }

    #[must_use]
    pub fn list(&self, sort: XSort, limit: usize) -> Vec<XPost> {
        let mut out: Vec<&XPost> = self.posts.values().collect();
        match sort {
            XSort::Engagement => out.sort_by(|a, b| {
                b.engagement
                    .cmp(&a.engagement)
                    .then(b.created.cmp(&a.created))
                    .then(a.id.cmp(&b.id))
            }),
            XSort::Recent => {
                out.sort_by(|a, b| b.created.cmp(&a.created).then(a.id.cmp(&b.id)));
            }
        }
        out.into_iter().take(limit).cloned().collect()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.posts.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.posts.is_empty()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn item(url: &str, published: Millis, category: NewsCategory) -> NewsItem {
        NewsItem {
            id: Arc::from(url),
            source: Arc::from(if category == NewsCategory::Crypto {
                "CoinDesk"
            } else {
                "WSJ"
            }),
            category,
            title: Arc::from("t"),
            url: Arc::from(url),
            published,
            summary: None,
        }
    }

    const NOW: Millis = 1_000 * HOUR;

    #[test]
    fn dedupes_by_url_and_orders_newest_first() {
        let mut s = NewsStore::default();
        assert!(s.insert(item("https://a/1", NOW - 3, NewsCategory::Crypto), NOW));
        assert!(s.insert(item("https://a/2", NOW - 1, NewsCategory::Markets), NOW));
        assert!(s.insert(item("https://a/3", NOW - 2, NewsCategory::Crypto), NOW));
        assert!(!s.insert(item("https://a/1", NOW, NewsCategory::Crypto), NOW));
        let urls = |v: Vec<NewsItem>| v.iter().map(|i| i.url.to_string()).collect::<Vec<_>>();
        assert_eq!(
            urls(s.list(None, None, 10)),
            ["https://a/2", "https://a/3", "https://a/1"]
        );
        assert_eq!(
            urls(s.list(Some(NewsCategory::Crypto), None, 10)),
            ["https://a/3", "https://a/1"]
        );
        assert_eq!(
            urls(s.list(None, Some(NOW - 2), 10)),
            ["https://a/2", "https://a/3"]
        );
        assert_eq!(urls(s.list(None, None, 1)), ["https://a/2"]);
    }

    #[test]
    fn retention_and_count_caps_hold() {
        let mut s = NewsStore::new(72 * HOUR, 3);
        assert!(!s.insert(
            item("https://old", NOW - 73 * HOUR, NewsCategory::Crypto),
            NOW
        ));
        for (i, t) in [5, 4, 3].into_iter().enumerate() {
            assert!(s.insert(
                item(&format!("https://x/{i}"), NOW - t, NewsCategory::Crypto),
                NOW
            ));
        }
        assert!(
            !s.insert(item("https://older", NOW - 9, NewsCategory::Crypto), NOW),
            "older than every item of a full store"
        );
        assert!(s.insert(item("https://newer", NOW - 1, NewsCategory::Crypto), NOW));
        assert_eq!(s.len(), 3);
        assert!(!s.insert(item("https://x/0", NOW - 5, NewsCategory::Crypto), NOW));
        s.prune(NOW + 72 * HOUR - 3);
        assert_eq!(s.len(), 2);
        s.prune(NOW + 73 * HOUR);
        assert!(s.is_empty());
    }

    #[test]
    fn sources_count_items_and_fetches() {
        let mut s = NewsStore::default();
        s.register_source("CoinDesk", NewsCategory::Crypto);
        s.register_source("CoinDesk", NewsCategory::Crypto);
        s.register_source("WSJ", NewsCategory::Markets);
        s.insert(item("https://a/1", NOW, NewsCategory::Crypto), NOW);
        s.record_fetch("CoinDesk", true, NOW);
        s.record_fetch("WSJ", false, NOW);
        let src = s.sources();
        assert_eq!(src.len(), 2);
        assert_eq!(
            (src[0].ok, src[0].last_fetch, src[0].items),
            (true, Some(NOW), 1)
        );
        assert_eq!(
            (src[1].ok, src[1].last_fetch, src[1].items),
            (false, None, 0)
        );
    }

    fn post(id: &str, created: Millis, engagement: u64) -> XPost {
        XPost {
            id: Arc::from(id),
            author: Arc::from("A"),
            handle: Arc::from("a"),
            text: Arc::from("t"),
            url: Arc::from("https://x.com/a/status/1"),
            created,
            likes: engagement,
            reposts: 0,
            replies: 0,
            quotes: 0,
            views: None,
            engagement,
        }
    }

    #[test]
    fn x_posts_rank_update_and_stay_bounded() {
        assert_eq!(XPost::score(10, 2, 3, 1, Some(1_250)), 28);
        assert_eq!(XPost::score(1, 0, 0, 0, None), 1);
        let mut f = XFeed::new(24 * HOUR, 2);
        assert_eq!((f.enabled, f.reason), (false, Some(XReason::NoToken)));
        assert!(f.upsert(post("1", NOW - 10, 5), NOW));
        assert!(f.upsert(post("2", NOW - 5, 50), NOW));
        assert!(!f.upsert(post("1", NOW - 10, 500), NOW), "known id updates");
        let ids = |v: Vec<XPost>| v.iter().map(|p| p.id.to_string()).collect::<Vec<_>>();
        assert_eq!(ids(f.list(XSort::Engagement, 10)), ["1", "2"]);
        assert_eq!(ids(f.list(XSort::Recent, 10)), ["2", "1"]);
        assert!(
            !f.upsert(post("3", NOW, 1), NOW),
            "weaker than every kept post"
        );
        assert!(f.upsert(post("4", NOW, 60), NOW));
        assert_eq!(ids(f.list(XSort::Engagement, 10)), ["1", "4"]);
        assert!(!f.upsert(post("5", NOW - 25 * HOUR, 1_000), NOW));
        f.prune(NOW + 24 * HOUR - 5);
        assert_eq!(ids(f.list(XSort::Recent, 1)), ["4"]);
    }
}
