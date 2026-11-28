//! Counting the Drive requests a benchmark makes, by route.
//!
//! The SDK reports one `http_request` event per logical API call (a 401
//! refresh and replay inside it is still one), one `storage_download` per
//! block fetched from storage, and higher-level operations such as
//! `open_revision` that contain some of those. They are kept apart and never
//! added together: a revision open and the requests it made are not two
//! requests.
//!
//! An API call's event carries the number of times it was sent (`attempts`:
//! the first send, retries and the replay after a token refresh). Those are
//! reported beside the calls as transport attempts, for calls that carry it.
//!
//! Only fixed facts are kept: the operation, a route with its ids replaced,
//! the outcome, a count and a total time. No URL, name, token or other
//! attribute is stored, and anything that does not look like a route is
//! counted as `other`.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use proton_sdk::telemetry::{Outcome, Telemetry, TelemetryEvent};

/// Routes kept apart before the rest go under `other`.
const MAX_ROUTES: usize = 48;
const OTHER: &str = "other";

/// What one kind of request cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub ok: u64,
    pub failed: u64,
    pub time: Duration,
    /// Sends of the calls that reported them.
    pub sends: u64,
    /// Calls that did not report their sends.
    pub unreported: u64,
}

impl Tally {
    pub fn total(&self) -> u64 {
        self.ok + self.failed
    }
}

/// Every count so far, keyed by kind and route.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// API calls, by route.
    pub api: BTreeMap<String, Tally>,
    /// Block downloads from storage.
    pub storage: Tally,
    /// Higher-level SDK operations, by name. They contain requests counted
    /// above.
    pub operations: BTreeMap<String, Tally>,
}

impl Counts {
    /// What happened between `earlier` and this snapshot.
    pub fn since(&self, earlier: &Counts) -> Counts {
        fn minus(
            a: &BTreeMap<String, Tally>,
            b: &BTreeMap<String, Tally>,
        ) -> BTreeMap<String, Tally> {
            a.iter()
                .filter_map(|(k, t)| {
                    let d = sub(t, &b.get(k).copied().unwrap_or_default());
                    (d.total() > 0).then(|| (k.clone(), d))
                })
                .collect()
        }
        fn sub(a: &Tally, b: &Tally) -> Tally {
            Tally {
                ok: a.ok - b.ok,
                failed: a.failed - b.failed,
                time: a.time.saturating_sub(b.time),
                sends: a.sends - b.sends,
                unreported: a.unreported - b.unreported,
            }
        }
        Counts {
            api: minus(&self.api, &earlier.api),
            storage: sub(&self.storage, &earlier.storage),
            operations: minus(&self.operations, &earlier.operations),
        }
    }

    pub fn api_total(&self) -> u64 {
        self.api.values().map(Tally::total).sum()
    }

    /// The transport attempts behind the API calls, or why there is no
    /// number.
    pub fn api_attempts(&self) -> String {
        let sends: u64 = self.api.values().map(|t| t.sends).sum();
        let unreported: u64 = self.api.values().map(|t| t.unreported).sum();
        match (unreported, self.api_total()) {
            (_, 0) => "0".to_owned(),
            (u, total) if u == total => "unavailable".to_owned(),
            (0, _) => sends.to_string(),
            (u, _) => format!("{sends}, and {u} calls that did not say"),
        }
    }

    /// Lines for a report: API calls by route, most first, then storage
    /// and the operations they belong to.
    pub fn report(&self, indent: &str) -> Vec<String> {
        let mut lines = vec![format!(
            "{indent}api calls: {}   transport attempts: {}   storage downloads: {}",
            self.api_total(),
            self.api_attempts(),
            self.storage.total()
        )];
        let mut routes: Vec<_> = self.api.iter().collect();
        routes.sort_by(|a, b| b.1.total().cmp(&a.1.total()).then(a.0.cmp(b.0)));
        for (route, t) in routes {
            lines.push(format!("{indent}  {}", line(route, t)));
        }
        if !self.operations.is_empty() {
            let ops: Vec<String> = self
                .operations
                .iter()
                .map(|(name, t)| format!("{name} {}", t.total()))
                .collect();
            lines.push(format!(
                "{indent}sdk operations (contain the above): {}",
                ops.join(", ")
            ));
        }
        lines
    }
}

fn line(route: &str, t: &Tally) -> String {
    let failed = match t.failed {
        0 => String::new(),
        n => format!(", {n} failed"),
    };
    let resent = t.sends.saturating_sub(t.total() - t.unreported);
    let failed = match resent {
        0 => failed,
        n => format!("{failed}, {n} resent"),
    };
    let mean = t.time.as_secs_f64() * 1000.0 / t.total().max(1) as f64;
    format!("{:>4}  {route}  ({mean:.0} ms mean{failed})", t.total())
}

/// A telemetry sink that only counts. Recording is a lock and a map update;
/// the report is formatted elsewhere.
#[derive(Default)]
pub struct RequestCounter {
    counts: Mutex<Counts>,
}

impl RequestCounter {
    pub fn snapshot(&self) -> Counts {
        self.counts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl Telemetry for RequestCounter {
    fn record(&self, event: &TelemetryEvent) {
        let mut counts = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        let tally = match event.operation {
            "http_request" => {
                let route = event
                    .attributes
                    .iter()
                    .find(|(k, _)| *k == "endpoint")
                    .map_or(OTHER.to_owned(), |(_, v)| route(v));
                let full = counts.api.len() >= MAX_ROUTES && !counts.api.contains_key(&route);
                let route = if full { OTHER.to_owned() } else { route };
                counts.api.entry(route).or_default()
            }
            "storage_download" => &mut counts.storage,
            "storage_upload" => return,
            name => {
                let full =
                    counts.operations.len() >= MAX_ROUTES && !counts.operations.contains_key(name);
                let name = if full || !is_word(name) { OTHER } else { name };
                counts.operations.entry(name.to_owned()).or_default()
            }
        };
        match event.outcome {
            Outcome::Success => tally.ok += 1,
            _ => tally.failed += 1,
        }
        if event.operation == "http_request" {
            let sends = event
                .attributes
                .iter()
                .find(|(k, _)| *k == "attempts")
                .and_then(|(_, v)| v.parse::<u64>().ok());
            match sends {
                Some(n) => tally.sends += n,
                None => tally.unreported += 1,
            }
        }
        tally.time += event.duration;
    }
}

/// `endpoint` as a route that can be printed: lower-case path segments and
/// `{placeholders}` only, with anything that could be an id replaced. The
/// SDK replaces ids already; this is the second lock on the door.
fn route(endpoint: &str) -> String {
    let path = endpoint.split(['?', '#']).next().unwrap_or_default();
    if path.is_empty() || path.len() > 200 {
        return OTHER.to_owned();
    }
    let segments: Vec<String> = path
        .trim_matches('/')
        .split('/')
        .map(|segment| {
            let placeholder = segment.len() > 2
                && segment.starts_with('{')
                && segment.ends_with('}')
                && is_word(&segment[1..segment.len() - 1]);
            if placeholder {
                return segment.to_owned();
            }
            let has_digit = segment.chars().any(|c| c.is_ascii_digit());
            let has_alpha = segment.chars().any(|c| c.is_ascii_alphabetic());
            let id_like = segment.len() >= 16
                || !is_word(segment)
                || segment.chars().any(|c| c.is_ascii_uppercase())
                || (has_digit && has_alpha && !is_version(segment));
            if id_like {
                "{id}".to_owned()
            } else {
                segment.to_owned()
            }
        })
        .collect();
    segments.join("/")
}

/// `v2`, `v4`: a version segment, not an id.
fn is_version(segment: &str) -> bool {
    segment.len() <= 3
        && segment.starts_with('v')
        && segment[1..].chars().all(|c| c.is_ascii_digit())
}

fn is_word(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "SecretShareToken42";

    fn event(
        operation: &'static str,
        outcome: Outcome,
        attrs: &[(&'static str, &str)],
    ) -> TelemetryEvent {
        TelemetryEvent {
            operation,
            outcome,
            duration: Duration::from_millis(10),
            attributes: attrs.iter().map(|(k, v)| (*k, (*v).to_owned())).collect(),
        }
    }

    #[test]
    fn a_share_token_never_reaches_the_report() {
        let counter = RequestCounter::default();
        for endpoint in [
            format!("drive/urls/{TOKEN}/info"),
            format!("drive/urls/{}/info", TOKEN.to_lowercase()),
            format!("drive/urls/x?token={TOKEN}"),
            format!("drive/urls/x#{TOKEN}"),
            format!("drive/unauth/{TOKEN}"),
        ] {
            counter.record(&event(
                "http_request",
                Outcome::Failure,
                &[
                    ("endpoint", &endpoint),
                    ("error", &format!("link {TOKEN} not found")),
                ],
            ));
        }
        counter.record(&event("open_revision", Outcome::Success, &[("uid", TOKEN)]));
        let report = counter.snapshot().report("").join("\n");
        assert!(
            !report.to_lowercase().contains(&TOKEN.to_lowercase()),
            "{report}"
        );
        assert!(report.contains("api calls: 5"), "{report}");
    }

    #[test]
    fn routes_keep_their_shape_and_lose_their_ids() {
        assert_eq!(route("drive/urls/{token}/info"), "drive/urls/{token}/info");
        assert_eq!(
            route("drive/unauth/v2/volumes/{id}/links/{id}"),
            "drive/unauth/v2/volumes/{id}/links/{id}"
        );
        assert_eq!(
            route("drive/v2/volumes/AbC123xyz/files"),
            "drive/v2/volumes/{id}/files"
        );
        assert_eq!(route("drive/shares/my-files"), "drive/shares/my-files");
        assert_eq!(route(""), OTHER);
    }

    #[test]
    fn kinds_are_counted_apart_and_phases_subtract() {
        let counter = RequestCounter::default();
        let api = |c: &RequestCounter| {
            c.record(&event(
                "http_request",
                Outcome::Success,
                &[("endpoint", "drive/v2/volumes/{id}/links")],
            ))
        };
        api(&counter);
        let opened = counter.snapshot();
        api(&counter);
        counter.record(&event("storage_download", Outcome::Success, &[]));
        counter.record(&event("storage_download", Outcome::Failure, &[]));
        counter.record(&event("open_revision", Outcome::Success, &[]));
        let read = counter.snapshot().since(&opened);
        assert_eq!(read.api_total(), 1);
        assert_eq!(
            read.storage,
            Tally {
                ok: 1,
                failed: 1,
                time: Duration::from_millis(20),
                ..Tally::default()
            }
        );
        assert_eq!(read.operations["open_revision"].total(), 1);
    }

    #[test]
    fn sends_are_counted_beside_calls_when_reported() {
        let counter = RequestCounter::default();
        let call = |attempts: Option<&str>| {
            let mut attrs = vec![("endpoint", "drive/volumes")];
            if let Some(n) = attempts {
                attrs.push(("attempts", n));
            }
            counter.record(&event("http_request", Outcome::Success, &attrs));
        };
        assert_eq!(counter.snapshot().api_attempts(), "0");
        call(None);
        assert_eq!(counter.snapshot().api_attempts(), "unavailable");
        call(Some("2"));
        call(Some("1"));
        let counts = counter.snapshot();
        assert_eq!(counts.api_attempts(), "3, and 1 calls that did not say");
        let report = counts.report("").join("\n");
        assert!(report.contains("1 resent"), "{report}");
        let only_reported = counts.since(&Counts {
            api: [(
                "drive/volumes".to_owned(),
                Tally {
                    ok: 1,
                    unreported: 1,
                    ..Tally::default()
                },
            )]
            .into(),
            ..Counts::default()
        });
        assert_eq!(only_reported.api_attempts(), "3");
    }

    #[test]
    fn routes_past_the_limit_go_under_other() {
        let counter = RequestCounter::default();
        for n in 0..(MAX_ROUTES + 5) {
            let endpoint = format!(
                "drive/route-{}",
                "x".repeat(n % 15 + 1) + &"y".repeat(n / 15)
            );
            counter.record(&event(
                "http_request",
                Outcome::Success,
                &[("endpoint", &endpoint)],
            ));
        }
        let counts = counter.snapshot();
        assert!(counts.api.len() <= MAX_ROUTES + 1);
        assert_eq!(counts.api_total(), (MAX_ROUTES + 5) as u64);
    }
}
