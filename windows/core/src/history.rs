use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub url: String,
    pub title: String,
    pub visits: u32,
    pub last: u64,
}

/// Local browsing history kept in memory and saved as one JSON array.
/// Capped so lookups stay well under a frame.
#[derive(Default)]
pub struct History {
    entries: Vec<Entry>,
    /// Lowercase URL and title of each entry, same order as `entries`, so
    /// completion does not lowercase every entry on every keystroke.
    lower: Vec<(String, String)>,
    /// Position of each URL in `entries`.
    index: HashMap<String, usize>,
}

const CAP: usize = 20_000;

fn bare(url: &str) -> &str {
    let s = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    s.strip_prefix("www.").unwrap_or(s)
}

fn lower(e: &Entry) -> (String, String) {
    (e.url.to_lowercase(), e.title.to_lowercase())
}

impl History {
    /// Builds the history from saved entries. Repeated URLs are merged.
    pub fn from_entries(entries: Vec<Entry>) -> Self {
        let mut h = History::default();
        for e in entries {
            match h.index.get(&e.url) {
                Some(&i) => {
                    let old = &mut h.entries[i];
                    old.visits = old.visits.saturating_add(e.visits);
                    if e.last >= old.last {
                        old.last = e.last;
                        if !e.title.is_empty() {
                            old.title = e.title;
                            h.lower[i].1 = old.title.to_lowercase();
                        }
                    }
                }
                None => h.push(e),
            }
        }
        h
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn push(&mut self, e: Entry) {
        self.index.insert(e.url.clone(), self.entries.len());
        self.lower.push(lower(&e));
        self.entries.push(e);
    }

    fn swap_remove(&mut self, i: usize) {
        let gone = self.entries.swap_remove(i);
        self.lower.swap_remove(i);
        self.index.remove(&gone.url);
        if let Some(moved) = self.entries.get(i) {
            self.index.insert(moved.url.clone(), i);
        }
    }

    pub fn visit(&mut self, url: &str, title: &str, now: u64) {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return;
        }
        if let Some(&i) = self.index.get(url) {
            let e = &mut self.entries[i];
            e.visits = e.visits.saturating_add(1);
            e.last = now;
            if !title.is_empty() {
                e.title = title.to_string();
                self.lower[i].1 = title.to_lowercase();
            }
            return;
        }
        if self.entries.len() >= CAP
            && let Some(i) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.last)
                .map(|(i, _)| i)
        {
            self.swap_remove(i);
        }
        self.push(Entry {
            url: url.to_string(),
            title: title.to_string(),
            visits: 1,
            last: now,
        });
    }

    pub fn set_title(&mut self, url: &str, title: &str) {
        if let Some(&i) = self.index.get(url) {
            self.entries[i].title = title.to_string();
            self.lower[i].1 = title.to_lowercase();
        }
    }

    pub fn remove(&mut self, url: &str) {
        if let Some(&i) = self.index.get(url) {
            self.swap_remove(i);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.lower.clear();
        self.index.clear();
    }

    /// Prefix matches on the URL (without scheme and `www.`) rank first, then
    /// word matches in the title. Ties go to frecency.
    pub fn complete(&self, query: &str, now: u64, limit: usize) -> Vec<&Entry> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let q_bare = bare(&q).to_string();
        let mut scored: Vec<(f64, &Entry)> = self
            .entries
            .iter()
            .zip(&self.lower)
            .filter_map(|(e, (url, title))| {
                let tier = if bare(url).starts_with(&q_bare) {
                    3.0
                } else if url.contains(&q) {
                    2.0
                } else if title.contains(&q) {
                    1.0
                } else {
                    return None;
                };
                let age_days = now.saturating_sub(e.last) as f64 / 86_400.0;
                let frecency = (e.visits as f64).ln_1p() / (1.0 + age_days / 7.0);
                let short = 1.0 / (1.0 + url.len() as f64 / 200.0);
                Some((tier * 10.0 + frecency + short, e))
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.into_iter().take(limit).map(|(_, e)| e).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> History {
        let mut h = History::default();
        h.visit("https://github.com/", "GitHub", 1000);
        h.visit("https://github.com/", "GitHub", 2000);
        h.visit("https://www.rust-lang.org/learn", "Learn Rust", 1500);
        h.visit("https://docs.rs/url", "url - Rust", 1500);
        h.visit("https://example.com/github-tips", "Tips", 1500);
        h.visit("void://settings", "Settings", 1500);
        h
    }

    #[test]
    fn prefix_first() {
        let h = sample();
        let got: Vec<&str> = h
            .complete("git", 3000, 5)
            .iter()
            .map(|e| e.url.as_str())
            .collect();
        assert_eq!(
            got,
            ["https://github.com/", "https://example.com/github-tips"]
        );
    }

    #[test]
    fn skips_www_and_scheme() {
        let h = sample();
        assert_eq!(
            h.complete("rust-lang", 3000, 5)[0].url,
            "https://www.rust-lang.org/learn"
        );
        assert_eq!(
            h.complete("https://docs", 3000, 5)[0].url,
            "https://docs.rs/url"
        );
    }

    #[test]
    fn title_match() {
        let h = sample();
        let got = h.complete("learn", 3000, 5);
        assert_eq!(got[0].url, "https://www.rust-lang.org/learn");
        assert!(h.complete("zzz", 3000, 5).is_empty());
        assert!(h.complete("  ", 3000, 5).is_empty());
    }

    #[test]
    fn visits_merge() {
        let h = sample();
        assert_eq!(h.entries().len(), 4);
        assert_eq!(h.entries()[0].visits, 2);
    }

    #[test]
    fn title_and_remove_keep_index() {
        let mut h = sample();
        h.set_title("https://docs.rs/url", "URL Crate");
        assert_eq!(
            h.complete("url crate", 3000, 5)[0].url,
            "https://docs.rs/url"
        );
        h.remove("https://github.com/");
        assert!(h.complete("github.com", 3000, 5).is_empty());
        h.visit("https://docs.rs/url", "", 4000);
        let e = h.entries().iter().find(|e| e.url == "https://docs.rs/url");
        assert_eq!(
            e.map(|e| (e.visits, e.title.as_str())),
            Some((2, "URL Crate"))
        );
        h.clear();
        h.visit("https://docs.rs/url", "", 5000);
        assert_eq!(h.entries().len(), 1);
    }

    #[test]
    fn duplicates_merge_on_load() {
        let e = |title: &str, visits, last| Entry {
            url: "https://a.com/".into(),
            title: title.into(),
            visits,
            last,
        };
        let h = History::from_entries(vec![e("Old", 2, 10), e("New", 3, 20)]);
        assert_eq!(h.entries(), [e("New", 5, 20)]);
        assert_eq!(h.complete("new", 30, 5).len(), 1);
    }

    #[test]
    fn cap_evicts_oldest() {
        let mut h = History::default();
        for i in 0..CAP as u64 + 1 {
            h.visit(&format!("https://e.com/{i}"), "", i);
        }
        assert_eq!(h.entries().len(), CAP);
        assert!(!h.entries().iter().any(|e| e.url == "https://e.com/0"));
    }
}
