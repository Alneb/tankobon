//! Questions to the sites that know chapter titles: asked slowly, asked again when a site says "not so fast", and the
//! answers kept for an hour. A site that stays silent is named, since "no answer" is not "no title".

use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const KEEP: Duration = Duration::from_secs(3600);
const APART: Duration = Duration::from_millis(400);
const MAX_WAIT: Duration = Duration::from_secs(10);
const MAX_BYTES: u64 = 16 << 20;

#[derive(Default)]
pub struct Lookups {
    /// `None`: the site answered that it has no such page.
    answers: Mutex<HashMap<String, (Instant, Option<Value>)>>,
    /// One question at a time, whatever the number of searches.
    turn: Mutex<()>,
}

/// What one try gave.
enum Answer {
    Got(Option<Value>),
    /// Asked too much, or in trouble; when it said, how long to wait.
    Later(Option<Duration>),
    Silent,
}

/// One search: remembers which sites did not answer.
pub struct Asking<'a> {
    all: &'a Lookups,
    unanswered: Mutex<BTreeSet<String>>,
}

impl Lookups {
    pub fn start(&self) -> Asking<'_> {
        Asking { all: self, unanswered: Mutex::default() }
    }
}

impl Asking<'_> {
    pub fn get(&self, url: &str) -> Option<Value> {
        self.get_with(url, &ask, &std::thread::sleep)
    }

    fn get_with(&self, url: &str, ask: &dyn Fn(&str) -> Answer, wait: &dyn Fn(Duration)) -> Option<Value> {
        let answers = || self.all.answers.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, v)) = answers().get(url)
            && at.elapsed() < KEEP
        {
            return v.clone();
        }
        let host = url.split('/').nth(2).unwrap_or(url).to_owned();
        if self.silent().contains(&host) {
            return None; // it will not answer the next page either
        }
        let _turn = self.all.turn.lock().unwrap_or_else(PoisonError::into_inner);
        for fallback in [3, 6, 10, 0] {
            wait(APART);
            match ask(url) {
                Answer::Got(v) => {
                    let mut a = answers();
                    a.retain(|_, (at, _)| at.elapsed() < KEEP);
                    a.insert(url.to_owned(), (Instant::now(), v.clone()));
                    return v;
                }
                Answer::Later(d) if fallback > 0 => wait(d.unwrap_or(Duration::from_secs(fallback)).min(MAX_WAIT)),
                Answer::Later(_) | Answer::Silent => break,
            }
        }
        self.unanswered.lock().unwrap_or_else(PoisonError::into_inner).insert(host);
        None
    }

    pub fn silent(&self) -> BTreeSet<String> {
        self.unanswered.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

fn ask(url: &str) -> Answer {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent(concat!("tankobon/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let Ok(res) = agent.get(url).call() else { return Answer::Silent };
    match res.status().as_u16() {
        429 | 500..=599 => {
            Answer::Later(res.headers().get("retry-after").and_then(|v| v.to_str().ok()?.trim().parse().ok()).map(Duration::from_secs))
        }
        200..=299 => {
            let mut bytes = Vec::new();
            match res.into_body().into_reader().take(MAX_BYTES).read_to_end(&mut bytes) {
                Ok(_) => Answer::Got(serde_json::from_slice(&bytes).ok()),
                Err(_) => Answer::Silent,
            }
        }
        _ => Answer::Got(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[test]
    fn a_busy_site_is_asked_again_and_a_silent_one_is_named() {
        let all = Lookups::default();
        let (asked, waits) = (Cell::new(0), RefCell::new(Vec::new()));
        let wait = |d: Duration| waits.borrow_mut().push(d);
        let busy_once = |_: &str| {
            asked.set(asked.get() + 1);
            if asked.get() == 1 { Answer::Later(Some(Duration::from_secs(99))) } else { Answer::Got(Some(Value::from(7))) }
        };
        let a = all.start();
        assert_eq!(a.get_with("https://w.org/a", &busy_once, &wait), Some(Value::from(7)));
        assert!(waits.borrow().contains(&MAX_WAIT) && a.silent().is_empty());
        // Kept: not asked a third time, not even by another search.
        assert_eq!(all.start().get_with("https://w.org/a", &busy_once, &wait), Some(Value::from(7)));
        assert_eq!(asked.get(), 2);

        asked.set(0);
        let never = |_: &str| {
            asked.set(asked.get() + 1);
            Answer::Later(None)
        };
        assert_eq!(a.get_with("https://w.org/b", &never, &wait), None);
        assert_eq!(a.get_with("https://w.org/c", &never, &wait), None);
        assert_eq!((asked.get(), a.silent().into_iter().collect::<Vec<_>>()), (4, vec!["w.org".to_owned()]));
        // The next search tries again.
        assert_eq!(all.start().get_with("https://w.org/b", &|_| Answer::Got(None), &wait), None);
        assert!(all.start().silent().is_empty());
    }
}
