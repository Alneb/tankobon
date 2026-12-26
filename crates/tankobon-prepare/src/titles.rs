//! Chapter titles, from a pasted list or page, or looked up: Wikipedia, then MangaDex, then the series' Fandom wiki, then
//! the wikis again under the series' other names. What each found is kept apart, so the owner can choose.
//!
//! Wikipedia goes first: "List of <series> chapters" exists only under the exact name, while a search on MangaDex
//! happily answers with another manga called "Monster".

use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub type Titles = BTreeMap<String, String>;
/// Asks an address for JSON; `None` when there is no answer.
pub type Get<'a> = &'a dyn Fn(&str) -> Option<Value>;

#[derive(Clone, Debug, Serialize)]
pub struct Found {
    /// Where from, for people.
    pub source: String,
    pub titles: Titles,
}

/// Looks titles up for the chapters `wanted`. Stops once all are found, unless `every` source is asked for.
pub fn lookup(series: &str, wanted: &BTreeSet<String>, every: bool, get: Get<'_>) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let series = work_name(series);
    if series.is_empty() {
        return out;
    }
    let done = |out: &[Found]| !every && wanted.iter().all(|k| out.iter().any(|f| f.titles.contains_key(k)));
    let add = |out: &mut Vec<Found>, source: String, titles: Titles| {
        if !titles.is_empty() {
            out.push(Found { source, titles });
        }
    };
    add(&mut out, "Wikipedia".into(), wikipedia(series, wanted, get));
    if done(&out) {
        return out;
    }
    let matches = mangadex_search(series, get);
    if let Some((name, titles)) = mangadex(&matches, get) {
        // A namesake's chapters look just as right, so say whose they are.
        let source = if title_similar(series, &name) { "MangaDex".into() } else { format!("MangaDex (“{name}”)") };
        add(&mut out, source, titles);
    }
    if done(&out) {
        return out;
    }
    add(&mut out, "Fandom".into(), fandom(series, wanted, get));
    for other in other_names(series, &matches).into_iter().take(2) {
        if done(&out) {
            break;
        }
        add(&mut out, format!("Wikipedia (“{other}”)"), wikipedia(&other, wanted, get));
        add(&mut out, format!("Fandom (“{other}”)"), fandom(&other, wanted, get));
    }
    out
}

/// A pasted list ("12 - Title" on each line) or the source of a web page with one.
pub fn from_text(text: &str) -> Titles {
    if text.contains("</") { titles_from_html(text) } else { parse_manual_titles(text) }
}

/// The work's name without its edition: chapters are listed under "One Piece", never "One Piece Definitive Edition".
fn work_name(series: &str) -> &str {
    let edition = crate::detect::re(
        r"(?i)[\s:,(\[–-]+(?:(?:the|official|digital(?:ly)?|full|colou?r(?:ed)?|definitive|deluxe|perfect|complete|collector'?s|master'?s|omnibus|anniversary|\d+(?:st|nd|rd|th))\s+)*(?:edition|colou?red(?:\s+(?:comics|manga))?|omnibus)[)\]\s]*$",
    );
    match edition.find(series) {
        Some(m) if m.start() > 0 => series[..m.start()].trim(),
        _ => series.trim(),
    }
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect()
}

struct Match {
    id: String,
    names: Vec<String>,
}

fn mangadex_search(series: &str, get: Get<'_>) -> Vec<Match> {
    let url = format!("https://api.mangadex.org/manga?title={}&limit=5&order%5Brelevance%5D=desc", encode(series));
    let v = get(&url).unwrap_or_default();
    let one = |m: &Value| {
        let a = &m["attributes"];
        let main = a["title"]["en"].as_str().or_else(|| a["title"].as_object()?.values().next()?.as_str());
        let others = a["altTitles"].as_array().into_iter().flatten().filter_map(Value::as_object).flatten();
        let others = others.filter(|(lang, _)| *lang == "en" || *lang == "ja-ro").filter_map(|(_, t)| t.as_str());
        Some(Match { id: m["id"].as_str()?.to_owned(), names: main.into_iter().chain(others).map(str::to_owned).collect() })
    };
    v["data"].as_array().map(|l| l.iter().filter_map(one).collect()).unwrap_or_default()
}

/// The first match that has titled chapters: a namesake one-shot often ranks first and has none.
fn mangadex(matches: &[Match], get: Get<'_>) -> Option<(String, Titles)> {
    matches.iter().find_map(|m| {
        let titles = mangadex_chapters(&m.id, get);
        (!titles.is_empty()).then(|| (m.names.first().cloned().unwrap_or_default(), titles))
    })
}

fn mangadex_chapters(id: &str, get: Get<'_>) -> Titles {
    let mut out = Titles::new();
    for lang in ["en", "es"] {
        for page in 0..10 {
            let url = format!(
                "https://api.mangadex.org/manga/{}/feed?translatedLanguage%5B%5D={lang}&limit=500&offset={}&order%5Bchapter%5D=asc",
                encode(id),
                page * 500
            );
            let Some(v) = get(&url) else { break };
            let items = v["data"].as_array().map_or(&[][..], Vec::as_slice);
            for a in items.iter().map(|c| &c["attributes"]) {
                if let (Some(n), Some(t)) = (a["chapter"].as_str(), a["title"].as_str().map(str::trim).filter(|t| !t.is_empty())) {
                    out.entry(n.to_owned()).or_insert_with(|| t.to_owned());
                }
            }
            if items.len() < 500 {
                break;
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    out
}

/// The series' other names ("Goodnight Punpun" is "Oyasumi Punpun" to the wikis), from the match that is this series.
fn other_names(series: &str, matches: &[Match]) -> Vec<String> {
    let Some(m) = matches.iter().find(|m| m.names.iter().any(|n| title_similar(n, series))) else { return Vec::new() };
    let mut seen = BTreeSet::from([series.to_lowercase()]);
    m.names.iter().filter(|n| seen.insert(n.to_lowercase())).cloned().collect()
}

fn wikitext(api: &str, page: &str, get: Get<'_>) -> Option<String> {
    let v = get(&format!("{api}?action=parse&page={}&prop=wikitext&format=json&redirects=1", encode(page)))?;
    v["parse"]["wikitext"]["*"].as_str().map(str::to_owned)
}

/// The series' chapter lists on Wikipedia, with the parts a long list is split into.
fn wikipedia(series: &str, wanted: &BTreeSet<String>, get: Get<'_>) -> Titles {
    let parts = crate::detect::re(&format!(r"\[\[(List of {} chapters \([^)\]]+\))", regex::escape(series)));
    // Taken from the end: the lists first, the article itself last.
    let mut queue =
        vec![format!("{series} (manga)"), series.to_owned(), format!("List of {series} volumes"), format!("List of {series} chapters")];
    let (mut seen, mut read, mut out) = (BTreeSet::new(), 0, Titles::new());
    while let Some(page) = queue.pop() {
        if read >= 12 || !seen.insert(page.clone()) {
            continue;
        }
        let Some(text) = wikitext("https://en.wikipedia.org/w/api.php", &page, get) else { continue };
        read += 1;
        queue.extend(parts.captures_iter(&text).map(|c| c[1].to_owned()));
        for (k, t) in extract_titles_scored(&text, wanted) {
            out.entry(k).or_insert(t);
        }
    }
    out
}

fn fandom(series: &str, wanted: &BTreeSet<String>, get: Get<'_>) -> Titles {
    let found = get(&format!("https://community.fandom.com/api/v1/Wikis/ByString?string={}&limit=3", encode(series))).unwrap_or_default();
    let Some(wiki) = found["items"][0]["url"].as_str().map(|u| u.trim_end_matches('/').replace("http://", "https://")) else {
        return Titles::new();
    };
    // The address comes from an answer: only a Fandom wiki is asked.
    let host = wiki.strip_prefix("https://").and_then(|r| r.split('/').next()).unwrap_or_default();
    if !host.ends_with(".fandom.com") || host.contains(['@', ':']) {
        return Titles::new();
    }
    let pages = ["Chapters_and_Volumes", "List_of_Chapters", "Chapter_Guide", "Chapters", "Manga_Chapters"];
    let read = |page: &&str| Some(extract_titles_scored(&wikitext(&format!("{wiki}/api.php"), page, get)?, wanted));
    pages.iter().filter_map(read).find(|t| !t.is_empty()).unwrap_or_default()
}

/// Run EVERY generic extractor over one page's wikitext and merge them BEST-FIRST: each
/// extractor yields a num→title map, scored by how many of this scan's WANTED chapters it
/// covers (ties: more entries wins). Different wikis/pages write chapter lists in wildly
/// different shapes — instead of one franken-regex, each shape is its own small pattern
/// and the scoreboard picks whatever fits this particular manga.
fn extract_titles_scored(wt: &str, wanted: &BTreeSet<String>) -> BTreeMap<String, String> {
    type Map = BTreeMap<String, String>;
    fn by_regex(wt: &str, re: &Regex) -> Map {
        let mut m = Map::new();
        for c in re.captures_iter(wt) {
            let key = c[1].trim_start_matches('0');
            let key = if key.is_empty() { "0" } else { key };
            let title = c[2].trim().trim_matches(|ch| ch == '\'' || ch == '"').trim();
            // `style=…`: the markup of a cell with nothing in it.
            if title.len() >= 2 && !title.starts_with('|') && !title.starts_with("style=") {
                m.entry(key.to_string()).or_insert_with(|| title.to_string());
            }
        }
        m
    }
    let shapes: [&str; 6] = [
        // `1. "Title"` and `001. {{Nihongo|"Title"|…}}` (GNL ChapterList, most list pages)
        r#"(\d{1,4})\.\s*(?:\{\{[Nn]ihongo\|\s*)?"([^"\n]{2,120})""#,
        // `* 12. {{Nihongo|''Title''|…}}` — nihongo bullets whose title isn't quoted
        r#"(\d{1,4})\.\s*\{\{[Nn]ihongo\|(?:''|")?([^"'|}\n]{2,120})"#,
        // `Chapter 12: "Title"` prose/bullets (Monster-style)
        r#"(?i)chapter\s+0*(\d{1,4})\b[^"\n]*"([^"\n]{1,120})""#,
        // wikitable rows: `| 12 || "Title"` / `| 12 || {{Nihongo|Title|…}}`
        r#"(?m)^\|\s*0*(\d{1,4})\s*\|\|\s*(?:\{\{[Nn]ihongo\|)?(?:''|")?([^"'|}\n]{2,120})"#,
        // fan-wiki links: `Chapter 12 | [[Title]]` / `[[Chapter 12]] – [[Title]]`
        r#"(?i)chapter[_ ]0*(\d{1,4})\s*(?:\|\s*|\]\]\s*[-–:]?\s*)\[\[([^\]|\n]{3,120})"#,
        // list items with a dash/colon: `* 12 – Title` / `;12: '''Title'''`
        r#"(?m)^[;*#]+\s*0*(\d{1,4})\s*[–—:-]\s*(?:'''|''|")?([^"'|}\n]{2,120})"#,
    ];
    let mut best: Vec<(usize, usize, Map)> = Vec::new();
    for pat in shapes {
        let Ok(re) = Regex::new(pat) else { continue };
        let m = by_regex(wt, &re);
        if m.is_empty() {
            continue;
        }
        let hits = wanted.iter().filter(|k| m.contains_key(*k)).count();
        best.push((hits, m.len(), m));
    }
    // The {{Numbered list}} template walker counts as one more extractor.
    let mut nl = Map::new();
    harvest_numbered_lists(wt, &mut nl);
    if !nl.is_empty() {
        let hits = wanted.iter().filter(|k| nl.contains_key(*k)).count();
        best.push((hits, nl.len(), nl));
    }
    best.sort_by_key(|b| std::cmp::Reverse((b.0, b.1)));
    let mut out = Map::new();
    for (_, _, m) in best {
        for (k, v) in m {
            out.entry(k).or_insert(v);
        }
    }
    out
}

/// `{{Numbered list|start=N |"Title" |{{nihongo|"Title"|新皇帝|…}} …}}` — every `|` item line
/// advances the chapter number from `start`; the English title is the first quoted string.
/// A parameter line (`|ChapterListCol2 =`) or the closing `}}` ends the current run.
fn harvest_numbered_lists(wt: &str, out: &mut BTreeMap<String, String>) {
    let re_start = crate::detect::re(r"(?i)\{\{Numbered list\|start=(\d{1,4})");
    let re_q = crate::detect::re(r#""([^"\n]{1,120})""#);
    let mut num: Option<u32> = None;
    for line in wt.lines() {
        let l = line.trim();
        if let Some(c) = re_start.captures(l) {
            num = c[1].parse().ok();
            continue;
        }
        if l.starts_with("}}") {
            num = None;
            continue;
        }
        if let (Some(n), Some(item)) = (num, l.strip_prefix('|')) {
            {
                if item.contains('=') && !item.contains('"') {
                    num = None;
                    continue;
                }
                if let Some(q) = re_q.captures(item) {
                    out.entry(n.to_string()).or_insert_with(|| q[1].trim().to_string());
                }
                num = Some(n + 1);
            }
        }
    }
}

/// Parse a user-pasted chapter list. Tolerates "1056 - Title", "Chapter 1056: Title",
/// "1056. Title", "1056\tTitle", "1056x1 - Extra" and blank/comment lines.
fn parse_manual_titles(text: &str) -> BTreeMap<String, String> {
    let re = crate::detect::re(r"(?i)^\s*(?:chapter\s+)?(\d{1,4})(?:[x.](\d{1,2}))?\s*[-–—:.\t]\s*(.+?)\s*$");
    let mut out = BTreeMap::new();
    for line in text.lines() {
        if let Some(c) = re.captures(line) {
            let num = c.get(1).map(|m| m.as_str().trim_start_matches('0')).filter(|s| !s.is_empty()).unwrap_or("0");
            let key = match c.get(2) {
                Some(sub) => format!("{num}.{}", sub.as_str()),
                None => num.to_string(),
            };
            out.insert(key, c[3].to_owned());
        }
    }
    out
}

/// Chapter list out of pasted HTML SOURCE. Strategy: strip scripts/styles, turn the row/cell
/// structure into lines and tabs, decode the common entities, then harvest chapter/title
/// pairs with tolerant patterns (quoted wiki style `1056 "Title"`, `Chapter 1056: Title`,
/// plain `1056 - Title`, table rows `1056<TAB>Title`). First hit per chapter wins; obvious
/// non-titles (dates, bare numbers) are rejected.
fn titles_from_html(html: &str) -> BTreeMap<String, String> {
    // 1 · drop script/style bodies, comments (no backreferences in the regex crate).
    let re_kill = crate::detect::re(r"(?is)<script[^>]*>.*?</script>|<style[^>]*>.*?</style>|<!--.*?-->");
    let s = re_kill.replace_all(html, " ");
    // 2 · structure → text: rows/list items/breaks become newlines, cells become tabs.
    let re_nl = crate::detect::re(r"(?i)</(tr|li|p|h\d|div)>|<br\s*/?>");
    let re_tab = crate::detect::re(r"(?i)</(td|th)>");
    let s = re_nl.replace_all(&s, "\n");
    let s = re_tab.replace_all(&s, "\t");
    let re_tags = crate::detect::re(r"(?s)<[^>]*>");
    let s = re_tags.replace_all(&s, "");
    let s = s
        .replace("&quot;", "\"")
        .replace("&#34;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&#160;", " ");
    // 3 · harvest, line by line. Patterns ordered from most to least specific.
    let pats = [
        // Chapter 1056: Title / Chapter 1056 - Title / Chapter 1056 "Title"
        crate::detect::re(r#"(?i)\bchapter\s+(\d{1,4})(?:[x.](\d))?\s*[-–—:.\t ]\s*"?([^"\t]{2,120}?)"?\s*$"#),
        // 1056 "Title" (the wiki convention) — quoted, anywhere in the line
        crate::detect::re(r#"(?m)\b(\d{1,4})(?:[x.](\d))?\s*[-–—:.\t ]?\s*"([^"\n]{2,120})""#),
        // 1056 - Title / 1056<TAB>Title at line start
        crate::detect::re(r"^\s*(\d{1,4})(?:[x.](\d))?\s*[-–—:.\t]\s*(.{2,120}?)\s*$"),
    ];
    let re_datey = crate::detect::re(
        r"(?i)^\d{4}[-/]\d|^(january|february|march|april|may|june|july|august|september|october|november|december)\b|^\d+\s*$|^isbn",
    );
    let mut out = BTreeMap::new();
    for line in s.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        for p in &pats {
            if let Some(c) = p.captures(line) {
                let num = c.get(1).map(|m| m.as_str().trim_start_matches('0')).filter(|x| !x.is_empty()).unwrap_or("0");
                if num == "0" {
                    continue;
                }
                let key = match c.get(2) {
                    Some(sub) => format!("{num}.{}", sub.as_str()),
                    None => num.to_string(),
                };
                let title = c.get(3).map(|m| m.as_str().trim().trim_matches('"').trim()).unwrap_or("");
                if title.len() < 2 || re_datey.is_match(title) {
                    continue;
                }
                out.entry(key).or_insert_with(|| title.to_string());
                break;
            }
        }
    }
    out
}

/// Loose title similarity: normalized (lowercase, alnum+spaces), one contains the other or
/// they share a majority of words. Deliberately forgiving — it only gates a WARNING.
fn title_similar(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>();
    let (na, nb) = (norm(a), norm(b));
    let (ca, cb) = (na.split_whitespace().collect::<Vec<_>>(), nb.split_whitespace().collect::<Vec<_>>());
    if ca.is_empty() || cb.is_empty() {
        return false;
    }
    let joined_a = ca.join(" ");
    let joined_b = cb.join(" ");
    if joined_a.contains(&joined_b) || joined_b.contains(&joined_a) {
        return true;
    }
    let common = ca.iter().filter(|w| cb.contains(w)).count();
    common * 2 >= ca.len().min(cb.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edition_is_looked_up_as_its_work() {
        for (name, work) in [
            ("One Piece Definitive Edition", "One Piece"),
            ("One Piece - Digital Colored Comics", "One Piece"),
            ("Hunter × Hunter Colored", "Hunter × Hunter"),
            ("Berserk (Deluxe Edition)", "Berserk"),
            ("Nausicaa 20th Anniversary Edition", "Nausicaa"),
            ("Aposimz", "Aposimz"),
            ("Blue Period", "Blue Period"),
            ("Colored", "Colored"),
        ] {
            assert_eq!(work_name(name), work);
        }
    }

    #[test]
    fn manual_titles_four_digit_and_sub() {
        let t = parse_manual_titles("1056 - The Will of Ohara\nChapter 1057: Finale\n5x1 - Extra\n1058.\tTab Title");
        assert_eq!(t.get("1056").map(String::as_str), Some("The Will of Ohara"));
        assert_eq!(t.get("1057").map(String::as_str), Some("Finale"));
        assert_eq!(t.get("5.1").map(String::as_str), Some("Extra"));
    }

    #[test]
    fn series_similarity() {
        assert!(title_similar("One Piece", "One Piece"));
        assert!(title_similar("one piece", "One Piece (Colored)"));
        assert!(!title_similar("One Piece", "Naruto"));
        // Containment counts as similar by design (subtitle variants shouldn't warn).
        assert!(title_similar("Berserk", "Berserk of Gluttony"));
    }

    #[test]
    fn html_extractor_wiki_table_and_lists() {
        let html = r#"<html><script>var x="Chapter 9999: nope";</script>
        <table><tr><td>1056</td><td>"The Will of Ohara"</td><td>2022-08-08</td></tr>
        <tr><td>1057</td><td>"Finale"</td><td>2022-08-28</td></tr></table>
        <ul><li>Chapter 1058: New Emperors</li><li>Chapter 1058.1 - Extra Story</li></ul>
        <p>1059 - The Incident With Hancock</p>
        <p>ISBN 978-1</p><p>August 2022</p></html>"#;
        let t = titles_from_html(html);
        assert_eq!(t.get("1056").map(String::as_str), Some("The Will of Ohara"));
        assert_eq!(t.get("1057").map(String::as_str), Some("Finale"));
        assert_eq!(t.get("1058").map(String::as_str), Some("New Emperors"));
        assert_eq!(t.get("1058.1").map(String::as_str), Some("Extra Story"));
        assert_eq!(t.get("1059").map(String::as_str), Some("The Incident With Hancock"));
        assert!(!t.contains_key("9999")); // scripts stripped
        assert!(t.values().all(|v| !v.to_lowercase().starts_with("august")));
    }

    #[test]
    fn wikitext_numbered_list_template() {
        let wt = "| LicensedISBN  = 978-1\n| ChapterListCol1 = \n{{Numbered list|start=1056\n|\"Cross Guild\"\n|{{nihongo|\"The End\"|終幕|Shūmaku}}\n|{{nihongo|\"New Emperors\"|新皇帝|\"Shin Kōtei\"}}\n}}\n";
        let mut out = BTreeMap::new();
        harvest_numbered_lists(wt, &mut out);
        assert_eq!(out.get("1056").map(String::as_str), Some("Cross Guild"));
        assert_eq!(out.get("1057").map(String::as_str), Some("The End"));
        assert_eq!(out.get("1058").map(String::as_str), Some("New Emperors"));
        assert!(!out.contains_key("978")); // ISBN param line never counts
    }

    /// The whole chain on canned answers: stops when all is found, and asks no host an answer made up.
    #[test]
    fn the_lookup_stops_when_everything_is_found() {
        let asked = std::cell::RefCell::new(Vec::new());
        let get = |url: &str| {
            asked.borrow_mut().push(url.to_owned());
            if url.contains("page=List%20of%20Rain%20chapters") {
                return Some(serde_json::json!({"parse": {"wikitext": {"*": "* 1. \"First\"\n* 2. \"Second\""}}}));
            }
            url.contains("ByString").then(|| serde_json::json!({"items": [{"url": "https://evil.example/x.fandom.com"}]}))
        };
        let want = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<BTreeSet<_>>();
        let found = lookup("Rain", &want(&["1", "2"]), false, &get);
        assert_eq!((found.len(), found[0].titles["2"].as_str()), (1, "Second"));
        assert!(asked.borrow().iter().all(|u| u.contains("wikipedia.org")));
        lookup("Rain", &want(&["3"]), false, &get);
        assert!(asked.borrow().iter().any(|u| u.contains("mangadex")) && !asked.borrow().iter().any(|u| u.contains("evil")));
    }
}
