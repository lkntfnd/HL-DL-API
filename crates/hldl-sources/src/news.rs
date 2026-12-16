//! Headlines from RSS 2.0 and Atom feeds: conditional GET, size cap, plain text only, http(s) links only.

use std::{sync::Arc, time::Duration};

use bytes::{Bytes, BytesMut};
use hldl_core::{Millis, NewsCategory, NewsItem, Store, now_ms};
use quick_xml::{Reader, events::Event};
use reqwest::header::{
    CONTENT_LENGTH, ETAG, HeaderValue, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED,
};
use tokio::sync::watch;

use crate::{
    ConfigError, SourceError,
    backoff::{Backoff, unit_random},
    config::{Kind, validate_url},
    hl_poll::PollHealth,
    info::map_reqwest_err,
    parse::{clean_text, is_format_char},
    shutdown::{shutdown_signal, sleep_or_shutdown},
};

pub(crate) const POLL_EVERY: Duration = Duration::from_secs(5 * 60);
const MAX_FAILURE_DELAY: Duration = Duration::from_secs(30 * 60);
const TIMEOUT: Duration = Duration::from_secs(20);
pub(crate) const MAX_BODY: usize = 2 << 20;
const MAX_ITEMS_PER_FEED: usize = 100;
/// Raw field text kept while parsing, before HTML is stripped.
const MAX_RAW_FIELD: usize = 64 << 10;
const MAX_TITLE: usize = 300;
const MAX_SUMMARY: usize = 400;
const MAX_URL: usize = 2_048;
const MAX_VALIDATOR: usize = 256;
pub const MAX_FEEDS: usize = 32;
const MAX_NAME: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewsFeedConfig {
    pub name: String,
    pub category: NewsCategory,
    pub url: String,
}

/// Each served RSS 2.0 with HTTP 200 and no redirect when checked on 2026-12-16 (UTC).
pub const DEFAULT_FEEDS: &[(&str, NewsCategory, &str)] = &[
    (
        "CoinDesk",
        NewsCategory::Crypto,
        "https://www.coindesk.com/arc/outboundfeeds/rss/",
    ),
    (
        "Cointelegraph",
        NewsCategory::Crypto,
        "https://cointelegraph.com/rss",
    ),
    ("Decrypt", NewsCategory::Crypto, "https://decrypt.co/feed"),
    (
        "The Block",
        NewsCategory::Crypto,
        "https://www.theblock.co/rss.xml",
    ),
    (
        "Bitcoin Magazine",
        NewsCategory::Crypto,
        "https://bitcoinmagazine.com/feed",
    ),
    (
        "MarketWatch",
        NewsCategory::Markets,
        "https://feeds.content.dowjones.io/public/rss/mw_topstories",
    ),
    (
        "WSJ Markets",
        NewsCategory::Markets,
        "https://feeds.content.dowjones.io/public/rss/RSSMarketsMain",
    ),
    (
        "Nasdaq",
        NewsCategory::Markets,
        "https://www.nasdaq.com/feed/rssoutbound?category=Markets",
    ),
    (
        "FT Markets",
        NewsCategory::Markets,
        "https://www.ft.com/markets?format=rss",
    ),
];

#[must_use]
pub fn default_news_feeds() -> Vec<NewsFeedConfig> {
    DEFAULT_FEEDS
        .iter()
        .map(|(name, category, url)| NewsFeedConfig {
            name: (*name).into(),
            category: *category,
            url: (*url).into(),
        })
        .collect()
}

/// `name|category|url` entries separated by `;`; errors name the entry, never echo it.
pub fn parse_news_feeds(raw: &str) -> Result<Vec<NewsFeedConfig>, ConfigError> {
    let mut out: Vec<NewsFeedConfig> = Vec::new();
    for (i, entry) in raw
        .split(';')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .enumerate()
    {
        let n = i + 1;
        let mut parts = entry.splitn(3, '|').map(str::trim);
        let (Some(name), Some(category), Some(url)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(ConfigError::NewsFeed(n, "expected name|category|url"));
        };
        let name_ok = !name.is_empty()
            && name.chars().count() <= MAX_NAME
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_' | '&'));
        if !name_ok {
            return Err(ConfigError::NewsFeed(
                n,
                "name must be 1-40 letters, digits, spaces or . - _ &",
            ));
        }
        let category = match category.to_ascii_lowercase().as_str() {
            "crypto" => NewsCategory::Crypto,
            "markets" => NewsCategory::Markets,
            _ => {
                return Err(ConfigError::NewsFeed(
                    n,
                    "category must be crypto or markets",
                ));
            }
        };
        if validate_url(url, "HLDL_NEWS_FEEDS", Kind::Http).is_err() {
            return Err(ConfigError::NewsFeed(
                n,
                "url must be https (http only to localhost) without credentials",
            ));
        }
        if out.iter().any(|f| f.name.eq_ignore_ascii_case(name)) {
            return Err(ConfigError::NewsFeed(n, "duplicate name"));
        }
        out.push(NewsFeedConfig {
            name: name.into(),
            category,
            url: url.into(),
        });
    }
    if out.len() > MAX_FEEDS {
        return Err(ConfigError::NewsFeed(MAX_FEEDS + 1, "at most 32 feeds"));
    }
    Ok(out)
}

/// Health feed name, `news_` plus the lower-case name with other characters as `_`.
#[must_use]
pub fn feed_name(name: &str) -> String {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    format!("news_{slug}")
}

const ENTITIES: &[(&str, char)] = &[
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("nbsp", ' '),
    ("ndash", '\u{2013}'),
    ("mdash", '\u{2014}'),
    ("hellip", '\u{2026}'),
    ("lsquo", '\u{2018}'),
    ("rsquo", '\u{2019}'),
    ("ldquo", '\u{201c}'),
    ("rdquo", '\u{201d}'),
    ("laquo", '\u{ab}'),
    ("raquo", '\u{bb}'),
    ("bull", '\u{2022}'),
    ("middot", '\u{b7}'),
    ("copy", '\u{a9}'),
    ("reg", '\u{ae}'),
    ("trade", '\u{2122}'),
    ("euro", '\u{20ac}'),
    ("pound", '\u{a3}'),
    ("yen", '\u{a5}'),
    ("cent", '\u{a2}'),
    ("deg", '\u{b0}'),
    ("times", '\u{d7}'),
];

fn entity(name: &str) -> Option<char> {
    if let Some(num) = name.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse().ok()?,
        };
        return char::from_u32(code);
    }
    ENTITIES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

/// Decodes named and numeric references; unknown ones stay as written.
pub(crate) fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let decoded = after
            .find(';')
            .filter(|&end| end <= 10)
            .and_then(|end| entity(&after[..end]).map(|c| (c, end)));
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    hay.as_bytes()
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

/// Tags become spaces; `script` and `style` lose their content; a `<` not starting a tag is text.
fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let is_tag = after
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?'));
        if !is_tag {
            out.push('<');
            rest = after;
            continue;
        }
        let Some(end) = after.find('>') else {
            rest = "";
            break;
        };
        let tag = &after[..end];
        rest = &after[end + 1..];
        let name: String = tag
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        if name == "script" || name == "style" {
            rest = find_ci(rest, &format!("</{name}")).map_or("", |j| &rest[j..]);
        }
        out.push(' ');
    }
    out.push_str(rest);
    out
}

/// HTML to one line of plain text, at most `max` characters.
pub(crate) fn plain_text(html: &str, max: usize) -> Option<String> {
    let text: String = decode_entities(&strip_tags(html))
        .chars()
        .filter(|c| !is_format_char(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<&str> = text.split_whitespace().collect();
    clean_text(&words.join(" "), max)
}

fn http_url(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.len() > MAX_URL {
        return None;
    }
    let u = reqwest::Url::parse(raw).ok()?;
    let ok = matches!(u.scheme(), "http" | "https")
        && u.host_str().is_some_and(|h| !h.is_empty())
        && u.username().is_empty()
        && u.password().is_none();
    let s = String::from(u);
    (ok && s.len() <= MAX_URL).then_some(s)
}

fn fnv64(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn epoch_ms(date: (i64, i64, i64), time: (i64, i64, i64), offset_min: i64) -> Option<Millis> {
    let (y, mo, d) = date;
    let (h, mi, s) = time;
    let valid = (1970..=9999).contains(&y)
        && (1..=12).contains(&mo)
        && (1..=31).contains(&d)
        && (0..24).contains(&h)
        && (0..60).contains(&mi)
        && (0..=60).contains(&s);
    valid.then(|| {
        ((days_from_civil(y, mo, d) * 86_400 + h * 3_600 + mi * 60 + s) - offset_min * 60) * 1_000
    })
}

fn num(s: &str) -> Option<i64> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

fn hms(s: &str) -> Option<(i64, i64, i64)> {
    let mut p = s.split(':');
    let h = num(p.next()?)?;
    let m = num(p.next()?)?;
    let sec = match p.next() {
        Some(x) => num(x.split('.').next()?)?,
        None => 0,
    };
    p.next().is_none().then_some((h, m, sec))
}

fn numeric_offset(z: &str) -> Option<i64> {
    let sign = match z.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits: String = z[1..].chars().filter(|c| *c != ':').collect();
    if digits.len() != 4 {
        return None;
    }
    let h = num(&digits[..2])?;
    let m = num(&digits[2..])?;
    Some(sign * (h * 60 + m))
}

/// RFC 3339 and `YYYY-MM-DD HH:MM:SS`, UTC when no zone is given.
fn iso_date(s: &str) -> Option<Millis> {
    let (date, rest) = s.split_at_checked(10)?;
    let mut d = date.split('-');
    let ymd = (num(d.next()?)?, num(d.next()?)?, num(d.next()?)?);
    let rest = rest.strip_prefix(['T', 't', ' '])?;
    let zone_at = rest
        .find(['Z', 'z', '+'])
        .or_else(|| rest.rfind('-'))
        .unwrap_or(rest.len());
    let (time, zone) = rest.split_at(zone_at);
    let offset = match zone {
        "" | "Z" | "z" => 0,
        z => numeric_offset(z)?,
    };
    epoch_ms(ymd, hms(time)?, offset)
}

/// RFC 822 / 1123 as used by RSS: optional weekday, optional seconds, two-digit years, named US zones.
fn rss_date(s: &str) -> Option<Millis> {
    let s = s.split_once(',').map_or(s, |(_, r)| r);
    let mut p = s.split_whitespace();
    let day = num(p.next()?)?;
    let month = p.next()?.get(..3)?.to_ascii_lowercase();
    let month = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ]
    .iter()
    .position(|m| *m == month)?;
    let year = num(p.next()?)?;
    let year = match year {
        0..=49 => year + 2000,
        50..=99 => year + 1900,
        y => y,
    };
    let time = hms(p.next()?)?;
    let offset = match p.next().unwrap_or("GMT").to_ascii_uppercase().as_str() {
        "GMT" | "UT" | "UTC" | "Z" => 0,
        "EDT" => -4 * 60,
        "EST" | "CDT" => -5 * 60,
        "CST" | "MDT" => -6 * 60,
        "MST" | "PDT" => -7 * 60,
        "PST" => -8 * 60,
        z => numeric_offset(z)?,
    };
    let month = i64::try_from(month).ok()? + 1;
    epoch_ms((year, month, day), time, offset)
}

pub(crate) fn parse_date(s: &str) -> Option<Millis> {
    let s = s.trim();
    iso_date(s).or_else(|| rss_date(s))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Title,
    Link,
    Summary,
    Content,
    Published,
    Updated,
}

#[derive(Debug, Default)]
struct RawEntry {
    title: String,
    link: String,
    summary: String,
    content: String,
    published: String,
    updated: String,
}

impl RawEntry {
    fn field(&mut self, f: Field) -> &mut String {
        match f {
            Field::Title => &mut self.title,
            Field::Link => &mut self.link,
            Field::Summary => &mut self.summary,
            Field::Content => &mut self.content,
            Field::Published => &mut self.published,
            Field::Updated => &mut self.updated,
        }
    }

    fn push(&mut self, f: Field, s: &str) {
        let buf = self.field(f);
        if buf.len() + s.len() <= MAX_RAW_FIELD {
            buf.push_str(s);
        }
    }

    fn into_item(self, source: &Arc<str>, category: NewsCategory, now: Millis) -> Option<NewsItem> {
        let title = plain_text(&self.title, MAX_TITLE)?;
        let url = http_url(&self.link)?;
        let summary = [&self.summary, &self.content]
            .into_iter()
            .find_map(|s| plain_text(s, MAX_SUMMARY))
            .filter(|s| *s != title);
        let published = [&self.published, &self.updated]
            .into_iter()
            .find_map(|s| parse_date(s))
            .map_or(now, |t| t.min(now));
        Some(NewsItem {
            id: Arc::from(format!("{:016x}", fnv64(&url))),
            source: Arc::clone(source),
            category,
            title: Arc::from(title),
            url: Arc::from(url),
            published,
            summary: summary.map(Arc::from),
        })
    }
}

fn field_of(name: &[u8]) -> Option<Field> {
    Some(match name {
        b"title" => Field::Title,
        b"link" => Field::Link,
        b"description" | b"summary" => Field::Summary,
        b"content" | b"encoded" => Field::Content,
        b"pubDate" | b"published" | b"date" | b"issued" => Field::Published,
        b"updated" | b"modified" => Field::Updated,
        _ => return None,
    })
}

/// Atom `<link href>`: the first without `rel` or with `rel="alternate"`.
fn atom_href(e: &quick_xml::events::BytesStart<'_>) -> Option<String> {
    let attr = |key: &[u8]| {
        e.attributes()
            .flatten()
            .find(|a| a.key.local_name().as_ref() == key)
            .and_then(|a| {
                a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                    .ok()
                    .map(|v| v.into_owned())
            })
    };
    let rel = attr(b"rel");
    if rel.as_deref().is_some_and(|r| r != "alternate") {
        return None;
    }
    attr(b"href")
}

/// Items in document order, at most [`MAX_ITEMS_PER_FEED`]; entries without a title or an http(s) link are skipped.
pub(crate) fn parse_feed(
    body: &[u8],
    source: &Arc<str>,
    category: NewsCategory,
    now: Millis,
) -> Result<(Vec<NewsItem>, usize), SourceError> {
    let text = std::str::from_utf8(body).map_err(|_| SourceError::Decode)?;
    let mut reader = Reader::from_str(text);
    let mut depth = 0_usize;
    let mut root: Option<bool> = None;
    let mut entry: Option<(usize, RawEntry)> = None;
    let mut capture: Option<(Field, usize)> = None;
    let mut items = Vec::new();
    let mut skipped = 0;
    loop {
        let ev = reader.read_event().map_err(|_| SourceError::Decode)?;
        match ev {
            Event::Start(e) => {
                depth += 1;
                let local = e.local_name();
                let name = local.as_ref();
                if root.is_none() {
                    root = Some(matches!(name, b"rss" | b"feed" | b"RDF"));
                }
                match &mut entry {
                    None if matches!(name, b"item" | b"entry") => {
                        entry = Some((depth, RawEntry::default()));
                    }
                    Some((at, raw)) if capture.is_none() && depth == *at + 1 => {
                        if name == b"link" && raw.link.is_empty() {
                            if let Some(href) = atom_href(&e) {
                                raw.link = href;
                            }
                        }
                        capture = field_of(name)
                            .filter(|f| raw.field(*f).is_empty())
                            .map(|f| (f, depth));
                    }
                    _ => {}
                }
            }
            Event::Empty(e) => {
                if let Some((at, raw)) = &mut entry {
                    if depth == *at && e.local_name().as_ref() == b"link" && raw.link.is_empty() {
                        raw.link = atom_href(&e).unwrap_or_default();
                    }
                }
            }
            Event::End(_) => {
                if capture.is_some_and(|(_, d)| d == depth) {
                    capture = None;
                }
                if entry.as_ref().is_some_and(|(at, _)| *at == depth) {
                    if let Some((_, raw)) = entry.take() {
                        match raw.into_item(source, category, now) {
                            Some(item) => items.push(item),
                            None => skipped += 1,
                        }
                        if items.len() >= MAX_ITEMS_PER_FEED {
                            break;
                        }
                    }
                }
                depth = depth.saturating_sub(1);
            }
            Event::Text(t) => {
                if let (Some((f, _)), Some((_, raw))) = (capture, &mut entry) {
                    raw.push(f, &t.decode().map_err(|_| SourceError::Decode)?);
                }
            }
            Event::CData(t) => {
                if let (Some((f, _)), Some((_, raw))) = (capture, &mut entry) {
                    raw.push(f, &t.decode().map_err(|_| SourceError::Decode)?);
                }
            }
            Event::GeneralRef(r) => {
                if let (Some((f, _)), Some((_, raw))) = (capture, &mut entry) {
                    let name = r.decode().map_err(|_| SourceError::Decode)?;
                    match entity(&name) {
                        Some(c) => raw.push(f, c.encode_utf8(&mut [0; 4])),
                        None => raw.push(f, &format!("&{name};")),
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if root != Some(true) {
        return Err(SourceError::Decode);
    }
    Ok((items, skipped))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Validators {
    etag: Option<String>,
    last_modified: Option<String>,
}

#[derive(Debug)]
pub(crate) enum Fetched {
    NotModified,
    Body(Bytes, Validators),
}

fn header_text(resp: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    resp.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty() && v.len() <= MAX_VALIDATOR)
        .map(str::to_owned)
}

pub(crate) async fn fetch(
    http: &reqwest::Client,
    url: &reqwest::Url,
    v: &Validators,
) -> Result<Fetched, SourceError> {
    let mut req = http.get(url.clone()).timeout(TIMEOUT).header(
        reqwest::header::ACCEPT,
        "application/rss+xml, application/atom+xml, application/xml;q=0.9, text/xml;q=0.8",
    );
    if let Some(h) = v
        .etag
        .as_deref()
        .and_then(|e| HeaderValue::from_str(e).ok())
    {
        req = req.header(IF_NONE_MATCH, h);
    }
    if let Some(h) = v
        .last_modified
        .as_deref()
        .and_then(|e| HeaderValue::from_str(e).ok())
    {
        req = req.header(IF_MODIFIED_SINCE, h);
    }
    let mut resp = req.send().await.map_err(|e| map_reqwest_err(&e))?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(Fetched::NotModified);
    }
    if status != reqwest::StatusCode::OK {
        return Err(SourceError::Status(status.as_u16()));
    }
    let declared = resp
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<usize>().ok());
    if declared.is_some_and(|n| n > MAX_BODY) {
        return Err(SourceError::Decode);
    }
    let validators = Validators {
        etag: header_text(&resp, ETAG),
        last_modified: header_text(&resp, LAST_MODIFIED),
    };
    let mut buf = BytesMut::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| map_reqwest_err(&e))? {
        if buf.len() + chunk.len() > MAX_BODY {
            return Err(SourceError::Decode);
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(Fetched::Body(buf.freeze(), validators))
}

fn failure_delay(backoff: &mut Backoff) -> Duration {
    backoff
        .next_delay(Duration::ZERO)
        .saturating_mul(30)
        .min(MAX_FAILURE_DELAY)
}

/// One task per feed; `start_after` spreads the first requests.
pub(crate) async fn run(
    store: Arc<Store>,
    http: reqwest::Client,
    feed: NewsFeedConfig,
    health_name: &'static str,
    start_after: Duration,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut health = PollHealth::new(health_name);
    let source: Arc<str> = Arc::from(feed.name.as_str());
    let url = match validate_url(&feed.url, "HLDL_NEWS_FEEDS", Kind::Http) {
        Ok(u) => u,
        Err(e) => {
            store.feeds.error(health_name, &e.to_string());
            return;
        }
    };
    if sleep_or_shutdown(start_after, &mut shutdown).await {
        return;
    }
    let mut validators = Validators::default();
    let mut backoff = Backoff::new();
    loop {
        let result = tokio::select! {
            r = fetch(&http, &url, &validators) => r,
            () = shutdown_signal(&mut shutdown) => return,
        };
        let now = now_ms();
        let result = result.and_then(|f| match f {
            Fetched::NotModified => Ok(None),
            Fetched::Body(body, v) => {
                parse_feed(&body, &source, feed.category, now).map(|parsed| Some((parsed, v)))
            }
        });
        let delay = match result {
            Ok(parsed) => {
                if let Some(((mut items, skipped), v)) = parsed {
                    if skipped > 0 {
                        tracing::debug!(feed = health_name, skipped, "feed entries skipped");
                    }
                    items.sort_by_key(|i| i.published);
                    for item in items {
                        store.ingest_news(item, now);
                    }
                    validators = v;
                }
                store.news.write().record_fetch(&feed.name, true, now);
                health.ok(&store);
                backoff.reset();
                POLL_EVERY.mul_f64(0.9 + 0.2 * unit_random())
            }
            Err(e) => {
                tracing::debug!(feed = health_name, error = %e, "news fetch failed");
                store.news.write().record_fetch(&feed.name, false, now);
                health.fail(&store, &e);
                failure_delay(&mut backoff)
            }
        };
        if sleep_or_shutdown(delay, &mut shutdown).await {
            return;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::test_http::{Canned, serve};

    const NOW: Millis = 1_797_500_000_000;

    fn parse(xml: &str) -> Result<(Vec<NewsItem>, usize), SourceError> {
        parse_feed(xml.as_bytes(), &Arc::from("Src"), NewsCategory::Crypto, NOW)
    }

    // Trimmed from the live CoinDesk and FT feeds.
    const RSS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:content="http://purl.org/rss/1.0/modules/content/" xmlns:atom="http://www.w3.org/2005/Atom" version="2.0">
<channel><title><![CDATA[CoinDesk]]></title><link>https://www.coindesk.com</link>
<atom:link href="https://www.coindesk.com/arc/outboundfeeds/rss/" rel="self" type="application/rss+xml"/>
<item><title><![CDATA[Bitcoin <b>slides</b> &amp; ether follows]]></title>
<link>https://www.coindesk.com/markets/2026/12/16/bitcoin-slides</link>
<guid isPermaLink="false">abc</guid>
<description><![CDATA[<p>Prices fell&nbsp;sharply.</p><script>alert(1)</script><style>p{}</style> Traders &#8217;sold&#8217;.]]></description>
<pubDate>Wed, 16 Dec 2026 21:13:58 +0000</pubDate></item>
<item><title>Fed &amp;lt;holds&amp;gt; rates &#x2014; again</title>
<link>https://www.ft.com/content/e8eb?syn=1</link>
<description>Rate &lt;i&gt;decision&lt;/i&gt;</description>
<pubDate>Wed, 16 Dec 2026 01:31 GMT</pubDate></item>
<item><title>Script link</title><link>javascript:alert(1)</link></item>
<item><title>Relative link</title><link>/news/1</link></item>
<item><title></title><link>https://example.com/no-title</link></item>
<item><title>No date</title><link>https://example.com/no-date</link><dc:date>garbage</dc:date></item>
</channel></rss>"#;

    #[test]
    fn rss_items_become_plain_text_with_http_links() {
        let (items, skipped) = parse(RSS).unwrap();
        assert_eq!(skipped, 3);
        let titles: Vec<&str> = items.iter().map(|i| &*i.title).collect();
        assert_eq!(
            titles,
            [
                "Bitcoin slides & ether follows",
                "Fed <holds> rates \u{2014} again",
                "No date"
            ]
        );
        let a = &items[0];
        assert_eq!(
            &*a.url,
            "https://www.coindesk.com/markets/2026/12/16/bitcoin-slides"
        );
        assert_eq!(
            a.summary.as_deref(),
            Some("Prices fell sharply. Traders \u{2019}sold\u{2019}.")
        );
        assert_eq!(a.published, 1_797_455_638_000);
        assert_eq!(a.id.len(), 16);
        assert_eq!((&*a.source, a.category), ("Src", NewsCategory::Crypto));
        assert_eq!(items[1].published, 1_797_384_660_000);
        assert_eq!(items[1].summary.as_deref(), Some("Rate decision"));
        assert_eq!(items[2].published, NOW, "unparsable date falls back to now");
    }

    const ATOM: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom"><title>Example</title>
<link href="https://example.com/" rel="alternate"/>
<entry><title type="html">&lt;em&gt;ETH&lt;/em&gt; upgrade ships</title>
<link rel="self" href="https://example.com/self/1"/>
<link rel="alternate" type="text/html" href="https://example.com/eth?a=1&amp;b=2"/>
<id>tag:example.com,2026:1</id>
<published>2026-12-16T10:00:00.500+02:00</published>
<updated>2026-12-16T12:00:00Z</updated>
<summary type="html">&lt;p&gt;The upgrade &lt;a href="x"&gt;went live&lt;/a&gt;.&lt;/p&gt;</summary>
</entry>
<entry><title>Only updated</title><link href="http://example.com/2"/><updated>2026-12-16T12:00:00Z</updated>
<content type="html">&lt;div&gt;Body text&lt;/div&gt;</content></entry>
<entry><title>Future</title><link href="https://example.com/3"/><updated>2099-01-01T00:00:00Z</updated></entry>
</feed>"#;

    #[test]
    fn atom_entries_use_alternate_links_and_dates() {
        let (items, skipped) = parse(ATOM).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(&*items[0].title, "ETH upgrade ships");
        assert_eq!(&*items[0].url, "https://example.com/eth?a=1&b=2");
        assert_eq!(items[0].published, 1_797_408_000_000);
        assert_eq!(items[0].summary.as_deref(), Some("The upgrade went live ."));
        assert_eq!(&*items[1].url, "http://example.com/2");
        assert_eq!(items[1].published, 1_797_422_400_000);
        assert_eq!(items[1].summary.as_deref(), Some("Body text"));
        assert_eq!(items[2].published, NOW, "future dates are clamped");
    }

    #[test]
    fn malformed_and_non_feed_documents_are_errors() {
        for bad in [
            "<rss><channel><item><title>x</title></channel></rss>",
            "<html><body>not a feed</body></html>",
            "plain text",
            "",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(
            parse_feed(
                b"<rss>\xff</rss>",
                &Arc::from("s"),
                NewsCategory::Crypto,
                NOW
            )
            .is_err()
        );
        let (items, _) = parse("<rss><channel></channel></rss>").unwrap();
        assert!(items.is_empty());
    }

    #[test]
    fn caps_hold_for_long_text_and_many_items() {
        let long = "word ".repeat(2_000);
        let mut xml = String::from("<rss><channel>");
        for i in 0..150 {
            xml.push_str(&format!(
                "<item><title>{long}</title><link>https://e.com/{i}</link><description>{long}</description></item>"
            ));
        }
        xml.push_str("</channel></rss>");
        let (items, _) = parse(&xml).unwrap();
        assert_eq!(items.len(), MAX_ITEMS_PER_FEED);
        assert!(items.iter().all(|i| i.title.chars().count() <= MAX_TITLE));
        assert!(items.iter().all(|i| {
            i.summary
                .as_deref()
                .is_some_and(|s| s.chars().count() <= MAX_SUMMARY)
        }));
        let url = format!("https://e.com/{}", "a".repeat(MAX_URL));
        let xml = format!(
            "<rss><channel><item><title>t</title><link>{url}</link></item></channel></rss>"
        );
        assert_eq!(parse(&xml).unwrap(), (Vec::new(), 1));
    }

    #[test]
    fn text_is_cleaned_of_control_and_format_characters() {
        assert_eq!(
            plain_text("a\u{202e}b\u{200b}\n\t c &#7; &unknown; &#0;", 64).as_deref(),
            Some("ab c &unknown;")
        );
        assert_eq!(
            plain_text("1 < 2 and <br/>3 > 2", 64).as_deref(),
            Some("1 < 2 and 3 > 2")
        );
        assert_eq!(plain_text("<p>  </p>", 64), None);
        assert_eq!(plain_text("<a href='x", 64), None);
    }

    #[test]
    fn dates_in_the_wild() {
        let t = 1_797_455_638_000;
        for s in [
            "Wed, 16 Dec 2026 21:13:58 +0000",
            "Wed, 16 Dec 2026 21:13:58 GMT",
            "16 Dec 2026 21:13:58 Z",
            "Wed, 16 Dec 2026 16:13:58 EST",
            "Wed, 16 Dec 2026 16:13:58 -0500",
            "2026-12-16T21:13:58Z",
            "2026-12-16T22:13:58+01:00",
            "2026-12-16 21:13:58",
            "2026-12-16T21:13:58.123456Z",
            " Wed, 16 Dec 26 21:13:58 UT ",
        ] {
            assert_eq!(parse_date(s), Some(t), "{s}");
        }
        for s in [
            "",
            "yesterday",
            "2026-13-01T00:00:00Z",
            "32 Dec 2026 00:00:00 GMT",
            "2026-12-16T21:13:58+1",
        ] {
            assert_eq!(parse_date(s), None, "{s}");
        }
    }

    #[test]
    fn feed_config_parses_and_rejects() {
        let f = parse_news_feeds(
            " A|crypto|https://a.example/rss ; B b|Markets|http://127.0.0.1:9/x ;",
        )
        .unwrap();
        assert_eq!(f.len(), 2);
        assert_eq!(f[1].category, NewsCategory::Markets);
        assert_eq!(feed_name(&f[1].name), "news_b_b");
        for (raw, n) in [
            ("A|crypto", 1),
            ("A|stocks|https://a.example", 1),
            ("A|crypto|http://a.example", 1),
            ("A|crypto|https://u:p@a.example", 1),
            ("A|crypto|https://a.example;a|crypto|https://b.example", 2),
            ("<x>|crypto|https://a.example", 1),
        ] {
            assert!(
                matches!(parse_news_feeds(raw), Err(ConfigError::NewsFeed(i, _)) if i == n),
                "{raw}"
            );
        }
        assert!(parse_news_feeds("").unwrap().is_empty());
        let many: Vec<String> = (0..33)
            .map(|i| format!("F{i}|crypto|https://e.com/{i}"))
            .collect();
        assert!(parse_news_feeds(&many.join(";")).is_err());
        assert_eq!(default_news_feeds().len(), DEFAULT_FEEDS.len());
        for f in default_news_feeds() {
            assert!(validate_url(&f.url, "f", Kind::Http).is_ok(), "{}", f.url);
        }
    }

    fn rss_with(n: usize) -> String {
        let items: String = (0..n)
            .map(|i| format!("<item><title>T{i}</title><link>https://e.com/{i}</link></item>"))
            .collect();
        format!("<rss><channel>{items}</channel></rss>")
    }

    #[tokio::test]
    async fn conditional_get_and_size_cap() {
        let http = crate::info::build_http(false).unwrap();
        let mut first = Canned::ok(rss_with(2));
        first.headers = vec![
            "Content-Type: application/rss+xml".into(),
            "ETag: \"v1\"".into(),
            "Last-Modified: Wed, 16 Dec 2026 21:13:58 GMT".into(),
        ];
        let not_modified = Canned {
            status: "304 Not Modified",
            headers: Vec::new(),
            body: Vec::new(),
            content_length: None,
        };
        let mut big = Canned::ok(b"<rss/>".to_vec());
        big.content_length = Some(u64::try_from(MAX_BODY).unwrap() + 1);
        let moved = Canned {
            status: "301 Moved Permanently",
            headers: vec!["Location: https://elsewhere.example/".into()],
            body: Vec::new(),
            content_length: None,
        };
        let (addr, seen) = serve(vec![first, not_modified, big, moved]);
        let url = reqwest::Url::parse(&format!("http://{addr}/feed")).unwrap();
        let Fetched::Body(body, v) = fetch(&http, &url, &Validators::default()).await.unwrap()
        else {
            panic!("expected a body");
        };
        assert_eq!(
            parse(std::str::from_utf8(&body).unwrap()).unwrap().0.len(),
            2
        );
        assert_eq!(v.etag.as_deref(), Some("\"v1\""));
        assert!(matches!(
            fetch(&http, &url, &v).await.unwrap(),
            Fetched::NotModified
        ));
        assert!(matches!(
            fetch(&http, &url, &v).await,
            Err(SourceError::Decode)
        ));
        assert!(matches!(
            fetch(&http, &url, &v).await,
            Err(SourceError::Status(301))
        ));
        let requests = seen.join().unwrap();
        assert!(!requests[0].to_ascii_lowercase().contains("if-none-match"));
        let second = requests[1].to_ascii_lowercase();
        assert!(second.contains("if-none-match: \"v1\""), "{second}");
        assert!(second.contains("if-modified-since: wed, 16 dec 2026 21:13:58 gmt"));
    }

    #[tokio::test]
    async fn poller_ingests_dedupes_and_reports_health() {
        let store = Arc::new(Store::new(hldl_core::StoreConfig::default()));
        let http = crate::info::build_http(false).unwrap();
        let (addr, _seen) = serve(vec![Canned::ok(rss_with(3))]);
        let feed = NewsFeedConfig {
            name: "Local".into(),
            category: NewsCategory::Markets,
            url: format!("http://127.0.0.1:{}/feed", addr.port()),
        };
        store
            .news
            .write()
            .register_source(&feed.name, feed.category);
        let mut rx = store.subscribe();
        let (tx, shutdown) = watch::channel(false);
        let task = tokio::spawn(run(
            Arc::clone(&store),
            http,
            feed,
            "news_local",
            Duration::ZERO,
            shutdown,
        ));
        let first = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(first, hldl_core::StreamEvent::News(_)));
        for _ in 0..50 {
            if store.news.read().len() == 3 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tx.send(true).unwrap();
        task.await.unwrap();
        let src = store.news.read().sources();
        assert_eq!((src[0].ok, src[0].items), (true, 3));
        let health = store.feeds.snapshot();
        assert_eq!(health[0].name, "news_local");
        assert!(health[0].connected);
        assert_eq!(
            store.news.read().list(None, None, 10)[0].category,
            NewsCategory::Markets
        );
    }
}
