//! `ComicInfo.xml`, the sidecar inside every CBZ the library writes, as Komga, Kavita, Mihon and Suwayomi read
//! it (the Anansi schema, v2.0). Only the fields tankobon fills are modelled; writing escapes every value.

use crate::ChapterNumber;
use std::fmt::Write as _;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComicInfo {
    pub series: String,
    pub title: Option<String>,
    pub number: Option<ChapterNumber>,
    pub volume: Option<u32>,
    pub page_count: Option<u32>,
    pub writer: Option<String>,
    pub penciller: Option<String>,
    /// The scanlation group.
    pub translator: Option<String>,
    /// Year, month, day (the chapter's upload date).
    pub date: Option<(i64, u32, u32)>,
    pub summary: Option<String>,
    pub genre: Vec<String>,
    pub language_iso: Option<String>,
    /// `YesAndRightToLeft` for manga read right to left.
    pub right_to_left: bool,
    pub web: Option<String>,
}

impl ComicInfo {
    pub fn to_xml(&self) -> String {
        let mut x = String::from(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ComicInfo xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" \
             xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n",
        );
        let mut el = |name: &str, v: &str| {
            let _ = writeln!(x, "  <{name}>{}</{name}>", escape(v));
        };
        if let Some(t) = &self.title {
            el("Title", t);
        }
        el("Series", &self.series);
        if let Some(n) = self.number {
            let s = n.as_f64().to_string();
            el("Number", &s);
        }
        if let Some(v) = self.volume {
            el("Volume", &v.to_string());
        }
        if let Some(s) = &self.summary {
            el("Summary", s);
        }
        if let Some(w) = &self.writer {
            el("Writer", w);
        }
        if let Some(p) = &self.penciller {
            el("Penciller", p);
        }
        if let Some(t) = &self.translator {
            el("Translator", t);
        }
        if !self.genre.is_empty() {
            el("Genre", &self.genre.join(", "));
        }
        if let Some(w) = &self.web {
            el("Web", w);
        }
        if let Some((y, m, d)) = self.date {
            el("Year", &y.to_string());
            el("Month", &m.to_string());
            el("Day", &d.to_string());
        }
        if let Some(c) = self.page_count {
            el("PageCount", &c.to_string());
        }
        if let Some(l) = &self.language_iso {
            el("LanguageISO", l);
        }
        if self.right_to_left {
            el("Manga", "YesAndRightToLeft");
        }
        x.push_str("</ComicInfo>\n");
        x
    }
}

/// The calendar date (UTC) of a time in seconds since 1970 (Howard Hinnant's days-to-civil).
pub fn date_of(secs: i64) -> (i64, u32, u32) {
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            // XML 1.0 forbids most control characters, even escaped: drop them.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => o.push(c),
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_escapes() {
        let ci = ComicInfo {
            series: "Tom & Jerry <Manga>".into(),
            title: Some("It's \"here\"\u{1}".into()),
            number: Some(ChapterNumber::from_tenths(125)),
            page_count: Some(20),
            right_to_left: true,
            ..Default::default()
        };
        let x = ci.to_xml();
        assert!(x.contains("<Series>Tom &amp; Jerry &lt;Manga&gt;</Series>"));
        assert!(x.contains("<Title>It&apos;s &quot;here&quot;</Title>"));
        assert!(x.contains("<Number>12.5</Number>"));
        assert!(x.contains("<PageCount>20</PageCount>"));
        assert!(x.contains("<Manga>YesAndRightToLeft</Manga>"));
        assert!(!x.contains("<Volume>"));
    }

    #[test]
    fn dates() {
        assert_eq!(date_of(0), (1970, 1, 1));
        assert_eq!(date_of(1_700_000_000), (2023, 11, 14));
        assert_eq!(date_of(951_782_400), (2000, 2, 29));
        let ci = ComicInfo { series: "S".into(), date: Some(date_of(1_700_000_000)), translator: Some("G".into()), ..Default::default() };
        let x = ci.to_xml();
        assert!(x.contains("<Year>2023</Year>") && x.contains("<Month>11</Month>") && x.contains("<Translator>G</Translator>"));
    }

    #[test]
    fn whole_numbers_have_no_decimal() {
        let ci = ComicInfo { series: "S".into(), number: Some(ChapterNumber::from_tenths(70)), ..Default::default() };
        assert!(ci.to_xml().contains("<Number>7</Number>"));
    }
}
