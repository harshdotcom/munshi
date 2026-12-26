//! Market headlines from the public feeds of Indian business newspapers.

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, FixedOffset};
use std::{collections::HashSet, thread};

pub const FEEDS: [(&str, &str); 5] = [
    (
        "Economic Times",
        "https://economictimes.indiatimes.com/markets/rssfeeds/1977021501.cms",
    ),
    ("Mint", "https://www.livemint.com/rss/markets"),
    (
        "Business Standard",
        "https://www.business-standard.com/rss/markets-106.rss",
    ),
    (
        "BusinessLine",
        "https://www.thehindubusinessline.com/markets/feeder/default.rss",
    ),
    (
        "CNBC-TV18",
        "https://www.cnbctv18.com/commonfeeds/v1/cne/rss/market.xml",
    ),
];
const PER_FEED: usize = 15;
/// Two headlines sharing this part of their words are the same story.
const SAME_STORY: f64 = 0.6;

#[derive(Debug, Clone, PartialEq)]
pub struct Story {
    pub source: String,
    pub title: String,
    pub link: String,
    pub about: String,
    pub time: DateTime<FixedOffset>,
}

/// Recent stories, newest first, and the names of feeds that failed.
pub fn latest(feeds: &[(&str, &str)], now: DateTime<FixedOffset>) -> (Vec<Story>, Vec<String>) {
    let answers: Vec<_> = thread::scope(|s| {
        let running: Vec<_> = feeds
            .iter()
            .map(|&(name, url)| (name, s.spawn(move || read(name, url))))
            .collect();
        running
            .into_iter()
            .map(|(name, t)| (name, t.join().unwrap_or_else(|_| anyhow::bail!("crashed"))))
            .collect()
    });
    let (mut all, mut failed) = (Vec::new(), Vec::new());
    for (name, answer) in answers {
        match answer {
            Ok(stories) => all.push(stories),
            Err(e) => {
                eprintln!("{name}: {e:#}");
                failed.push(name.to_owned());
            }
        }
    }
    // A quiet day or a weekend may need a longer look back.
    let within = |hours| recent(&all, now, hours);
    let day = within(24);
    (if day.len() >= 5 { day } else { within(72) }, failed)
}

fn recent(feeds: &[Vec<Story>], now: DateTime<FixedOffset>, hours: i64) -> Vec<Story> {
    let mut stories: Vec<Story> = Vec::new();
    for feed in feeds {
        let mut fresh: Vec<_> = feed
            .iter()
            .filter(|s| {
                s.time <= now + Duration::minutes(10) && now - s.time <= Duration::hours(hours)
            })
            .collect();
        fresh.sort_by_key(|s| std::cmp::Reverse(s.time));
        stories.extend(fresh.into_iter().take(PER_FEED).cloned());
    }
    stories.sort_by_key(|s| std::cmp::Reverse(s.time));
    let mut kept: Vec<Story> = Vec::new();
    for s in stories {
        if kept.iter().all(|k| !same_story(&k.title, &s.title)) {
            kept.push(s);
        }
    }
    kept
}

fn same_story(a: &str, b: &str) -> bool {
    let words = |t: &str| -> HashSet<String> {
        t.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() > 2)
            .map(str::to_owned)
            .collect()
    };
    let (a, b) = (words(a), words(b));
    let shared = a.intersection(&b).count() as f64;
    shared / a.union(&b).count().max(1) as f64 >= SAME_STORY
}

fn read(name: &str, url: &str) -> Result<Vec<Story>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .build()
        .into();
    let body = agent
        .get(url)
        .header("User-Agent", "rss-reader/1.0")
        .call()?
        .body_mut()
        .with_config()
        .limit(5_000_000)
        .read_to_vec()?;
    parse(name, &body)
}

fn parse(name: &str, body: &[u8]) -> Result<Vec<Story>> {
    let channel = rss::Channel::read_from(body.trim_ascii_start()).context("not a news feed")?;
    Ok(channel
        .items
        .into_iter()
        .filter_map(|i| {
            let title = plain(&i.title?);
            let link = i.link?.trim().to_owned();
            let time = DateTime::parse_from_rfc2822(i.pub_date?.trim()).ok()?;
            let safe = link.starts_with("https://") && !link.contains(char::is_whitespace);
            (!title.is_empty() && safe).then(|| Story {
                source: name.to_owned(),
                title: title.chars().take(200).collect(),
                link,
                about: plain(&i.description.unwrap_or_default())
                    .chars()
                    .take(300)
                    .collect(),
                time,
            })
        })
        .collect())
}

/// Removes tags and turns HTML codes such as `&#39;` into characters.
fn plain(html: &str) -> String {
    let (mut text, mut in_tag) = (String::new(), false);
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                text.push(' ');
            }
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    for (code, c) in [
        ("&nbsp;", " "),
        ("&#39;", "'"),
        ("&#039;", "'"),
        ("&apos;", "'"),
        ("&rsquo;", "’"),
        ("&lsquo;", "‘"),
        ("&quot;", "\""),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&amp;", "&"),
    ] {
        text = text.replace(code, c);
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(items: &[(&str, &str, &str)]) -> Vec<u8> {
        let items: String = items
            .iter()
            .map(|(t, l, d)| {
                format!(
                    "<item><title><![CDATA[{t}]]></title><link>{l}</link><pubDate>{d}</pubDate>\
                         <description>&lt;img src='x'&gt;About &amp;amp; more</description></item>"
                )
            })
            .collect();
        format!(
            "\n<rss version=\"2.0\"><channel><title>T</title><link>https://t</link>\
                 <description>D</description>{items}</channel></rss>"
        )
        .into_bytes()
    }

    #[test]
    fn keeps_recent_safe_and_different_stories() {
        let now = "2026-12-28T18:30:00+05:30".parse().unwrap();
        let today = "Mon, 28 Dec 2026 17:00:00 +0530";
        let a = parse(
            "A",
            &feed(&[
                (
                    "Nifty falls 1% as banks slide; Sensex down 800 points",
                    "https://a/1",
                    today,
                ),
                (
                    "Markets &amp; you: RBI&#39;s plan",
                    "https://a/2",
                    "Mon, 28 Dec 2026 12:00:00 +0530",
                ),
                (
                    "Old story",
                    "https://a/3",
                    "Tue, 23 Apr 2024 15:46:31 +0530",
                ),
                ("Bad link", "javascript:alert(1)", today),
                ("No date", "https://a/4", "soon"),
            ]),
        )
        .unwrap();
        assert_eq!(a.len(), 3);
        let b = parse(
            "B",
            &feed(&[(
                "Nifty falls 1% as banks slide, Sensex down 800 points today",
                "https://b/1",
                "Mon, 28 Dec 2026 16:00:00 +0530",
            )]),
        )
        .unwrap();
        let kept = recent(&[a, b], now, 24);
        let titles: Vec<_> = kept.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Nifty falls 1% as banks slide; Sensex down 800 points",
                "Markets & you: RBI's plan"
            ]
        );
        assert_eq!(kept[0].about, "About & more");
        assert!(parse("C", b"<html>sorry</html>").is_err());
    }
}
