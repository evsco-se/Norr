//! Address bar suggestions from history and bookmarks. Everything is matched
//! in memory on this computer. Nothing typed is sent anywhere before Enter.
use crate::navigation::Bookmark;
use std::collections::HashMap;

pub struct Visit<'a> {
    pub url: &'a str,
    pub title: &'a str,
    pub visited: u64,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub title: String,
    pub url: String,
    pub bookmark: bool,
}

const LIMIT: usize = 7;
const DAY: u64 = 24 * 3600 * 1000;

/// The address as people type it, without scheme, www and a trailing slash.
pub fn bare(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    match rest.strip_suffix('/') {
        Some(host) if !host.contains('/') => host,
        _ => rest,
    }
}

fn score(query: &str, words: &[&str], address: &str, title: &str) -> Option<f32> {
    let address = address.to_lowercase();
    let title = title.to_lowercase();
    if !words
        .iter()
        .all(|w| address.contains(w) || title.contains(w))
    {
        return None;
    }
    let mut points = 0.;
    if address.starts_with(query) {
        points += 100.;
        // The site itself before one of its pages.
        if !address.contains('/') {
            points += 25.;
        }
    }
    for word in words {
        if title
            .split(|c: char| !c.is_alphanumeric())
            .any(|t| t.starts_with(word))
        {
            points += 20.;
        }
        if address
            .split(['.', '/', '-', '?', '=', '&'])
            .any(|t| t.starts_with(word))
        {
            points += 12.;
        }
    }
    Some(points)
}

pub fn rank<'a>(
    text: &str,
    visits: impl Iterator<Item = Visit<'a>>,
    bookmarks: &[Bookmark],
    now: u64,
) -> Vec<Hit> {
    let lower = text.trim().to_lowercase();
    let query = bare(&lower);
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    // Keep input order for ties and copy only the results shown in the popup.
    struct Candidate<'s> {
        points: f32,
        title: &'s str,
        url: &'s str,
        bookmark: bool,
    }
    let mut found = Vec::new();
    let mut first = HashMap::new();
    for b in bookmarks {
        let address = bare(&b.url);
        if let Some(points) = score(query, &words, address, &b.title) {
            // Distinct bookmarks may have the same bare address. History
            // boosts the first match, leaving the other bookmarks intact.
            first.entry(address).or_insert(found.len());
            found.push(Candidate {
                points: points + 25.,
                title: &b.title,
                url: &b.url,
                bookmark: true,
            });
        }
    }
    for v in visits {
        let address = bare(v.url);
        let Some(mut points) = score(query, &words, address, v.title) else {
            continue;
        };
        let days = now.saturating_sub(v.visited) / DAY;
        points += (v.count as f32).max(1.).ln() * 9. + 15. / (1. + days as f32);
        let index = *first.entry(address).or_insert(found.len());
        if let Some(old) = found.get_mut(index) {
            old.points = old.points.max(points + 25.);
        } else {
            found.push(Candidate {
                points,
                title: v.title,
                url: v.url,
                bookmark: false,
            });
        }
    }
    found.sort_by(|a, b| b.points.total_cmp(&a.points));
    found
        .into_iter()
        .take(LIMIT)
        .map(|hit| Hit {
            title: hit.title.to_owned(),
            url: hit.url.to_owned(),
            bookmark: hit.bookmark,
        })
        .collect()
}

/// Finish the site name while typing: "exp" gives "expressen.se".
pub fn complete(text: &str, best: &Hit) -> Option<String> {
    if text.is_empty() || text.contains(char::is_whitespace) || text.contains("://") {
        return None;
    }
    let address = bare(&best.url);
    let head = address.get(..text.len())?;
    if !head.eq_ignore_ascii_case(text) {
        return None;
    }
    let rest = &address[text.len()..];
    // Stop at the next slash, so one Enter opens the site and not a deep link.
    let end = rest
        .find('/')
        .map_or(rest.len(), |i| if i == 0 { rest.len() } else { i });
    let rest = &rest[..end];
    (!rest.is_empty() && rest.len() <= 200).then(|| format!("{text}{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit<'a>(url: &'a str, title: &'a str, count: u32) -> Visit<'a> {
        Visit {
            url,
            title,
            visited: 10 * DAY,
            count,
        }
    }
    fn mark(url: &str, title: &str) -> Bookmark {
        Bookmark {
            url: url.into(),
            title: title.into(),
            folder: String::new(),
        }
    }

    #[test]
    fn often_visited_sites_come_first_and_duplicates_are_merged() {
        let visits = [
            visit(
                "https://www.expressen.se/nyheter/lang-artikel",
                "Nyheter",
                1,
            ),
            visit("https://www.expressen.se/", "Expressen", 40),
            visit("https://example.org/", "Express för alla", 2),
        ];
        let hits = rank(
            "exp",
            visits.into_iter(),
            &[mark("https://www.expressen.se/", "Exp")],
            10 * DAY,
        );
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].url, "https://www.expressen.se/");
        assert!(hits[0].bookmark);
        assert_eq!(complete("exp", &hits[0]).as_deref(), Some("expressen.se"));
        assert_eq!(complete("EXP", &hits[0]).as_deref(), Some("EXPressen.se"));
    }

    #[test]
    fn history_boosts_only_the_first_bookmark_with_the_same_bare_address() {
        let bookmarks = [
            mark("https://same-a.test/", "A"),
            mark("http://www.same-b.test/", "B1"),
            mark("https://same-b.test/", "B2"),
        ];
        let visits = [visit("https://www.same-b.test/", "Other", 40)];
        let hits = rank("same", visits.into_iter(), &bookmarks, 10 * DAY);
        assert_eq!(hits.len(), 3);
        for (hit, i) in hits.iter().zip([1, 0, 2]) {
            assert!(hit.bookmark);
            assert_eq!(hit.url, bookmarks[i].url);
            assert_eq!(hit.title, bookmarks[i].title);
        }
    }

    #[test]
    fn visits_merge_before_truncation_and_equal_scores_keep_input_order() {
        let urls: Vec<_> = (0..1000)
            .map(|i| format!("https://site-{i}.test/"))
            .collect();
        let visits = urls
            .iter()
            .map(|url| visit(url, "Original", 1))
            .chain([visit("http://www.site-999.test/", "Duplicate", 50)]);
        let hits = rank("site", visits, &[], 10 * DAY);
        assert_eq!(hits.len(), LIMIT);
        assert_eq!(hits[0].url, urls[999]);
        assert_eq!(hits[0].title, "Original");
        assert!(!hits[0].bookmark);
        for (hit, url) in hits[1..].iter().zip(&urls) {
            assert_eq!(&hit.url, url);
        }
    }

    #[test]
    fn every_word_must_match_and_odd_text_is_safe() {
        let visits = || {
            [visit(
                "https://trafikverket.se/jarnvag",
                "Järnväg och spår",
                3,
            )]
            .into_iter()
        };
        assert_eq!(rank("järnväg trafik", visits(), &[], 0).len(), 1);
        assert!(rank("järnväg buss", visits(), &[], 0).is_empty());
        assert!(rank("   ", visits(), &[], 0).is_empty());
        let hit = &rank("trafik", visits(), &[], 0)[0];
        assert_eq!(
            complete("trafikverket.se/j", hit).as_deref(),
            Some("trafikverket.se/jarnvag")
        );
        assert_eq!(complete("ö", hit), None);
        assert_eq!(
            complete("trafikverket.se", hit).as_deref(),
            Some("trafikverket.se/jarnvag")
        );
        assert_eq!(complete("två ord", hit), None);
    }

    #[test]
    fn bare_addresses_match_what_people_type() {
        assert_eq!(bare("https://www.svt.se/"), "svt.se");
        assert_eq!(bare("http://localhost:8080/a/"), "localhost:8080/a/");
        assert_eq!(bare("svt"), "svt");
    }
}
