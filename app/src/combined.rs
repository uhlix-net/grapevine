//! The one chat list: Google Messages chats (read from the page) and Signal chats, newest
//! first. Google only shows times as text ("10:42 AM", "Mon", "Dec 3"), so those are turned
//! into approximate moments for the ordering.

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone};

use crate::signal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Messages,
    Signal,
}

/// A Google Messages chat as the page lists it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct GoogleChat {
    pub id: String,
    pub name: String,
    pub snippet: String,
    pub time: String,
    pub unread: bool,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub source: Source,
    /// Google conversation id, or Signal chat key.
    pub key: String,
    pub name: String,
    pub snippet: String,
    pub time_label: String,
    pub unread: u32,
    pub group: bool,
    /// Signal only: archived or muted on this computer.
    pub archived: bool,
    pub muted: bool,
    sort_ms: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChatFilter {
    All,
    Unread,
    Service(Source),
}

impl ChatFilter {
    pub fn matches(self, row: &Row, needle: &str) -> bool {
        let included = match self {
            Self::All => true,
            Self::Unread => row.unread > 0,
            Self::Service(source) => row.source == source,
        };
        included && (needle.is_empty()
            || row.name.to_lowercase().contains(needle)
            || row.snippet.to_lowercase().contains(needle))
    }
}

/// A question Google's page is asking, to be asked by the app instead.
pub struct GooglePrompt {
    pub title: String,
    pub text: String,
    pub buttons: Vec<String>,
    /// Each checkbox's label and whether it is ticked.
    pub checks: Vec<(String, bool)>,
}

pub fn parse_google_prompt(body: &str) -> Option<GooglePrompt> {
    let cut = |s: &str| s.chars().take(600).collect::<String>();
    let mut parts = body.split('\x1e');
    let title = cut(parts.next()?);
    let text = cut(parts.next()?);
    let buttons: Vec<String> = parts.next()?.split('\x1f').filter(|b| !b.is_empty()).take(4).map(cut).collect();
    let checks = parts.take(6).filter_map(|c| c.split_once('\x1f')).map(|(label, on)| (cut(label), on == "1")).collect();
    (!buttons.is_empty()).then_some(GooglePrompt { title, text, buttons, checks })
}

/// Reads the page's report: records split by \x1e, fields by \x1f (id, name, snippet, time, unread).
pub fn parse_google_report(body: &str) -> Vec<GoogleChat> {
    body.split('\x1e')
        .filter_map(|rec| {
            let f: Vec<&str> = rec.split('\x1f').collect();
            if f.len() < 5 || f[0].is_empty() || f[1].trim().is_empty() {
                return None;
            }
            Some(GoogleChat {
                id: f[0].to_owned(),
                name: f[1].trim().to_owned(),
                snippet: f[2].trim().to_owned(),
                time: f[3].trim().to_owned(),
                unread: f[4] == "1",
            })
        })
        .collect()
}

/// One line of an open Google conversation: a message, or a date line between messages.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoogleItem {
    pub divider: bool,
    pub outgoing: bool,
    /// What the page shows about this account's message.
    pub status: signal::Status,
    /// In group chats, who sent it.
    pub sender: String,
    pub text: String,
    /// Google's own time text ("9:45 AM"), when the page shows one.
    pub time: String,
    /// "Photo", "Video", "Voice message" or "Attachment" for messages the app can't show.
    pub media: String,
    pub photos: Vec<crate::photo::Photo>,
    /// The message this one replies to, as the page shows it ("Ann: see you"), if any.
    pub quote: String,
    /// How the page names this message, so a reply can find it again after more arrive.
    pub key: String,
    /// Emoji reactions to it, with how many people chose each.
    pub reactions: Vec<(String, u32)>,
}

/// The conversation open on the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoogleConv {
    pub id: String,
    /// The page's message list was found (so an empty list really is empty).
    pub found: bool,
    pub items: Vec<GoogleItem>,
}

/// Reads "<id>|<found>|<records>": records split by \x1e, fields by \x1f (kind, sent, sender,
/// text, time, media (sent is "0" or "1", with p, s, d or r for the status), and then optionally the quoted message and the message's key and
/// its reactions ("emoji=count,..."), followed by JPEG thumbnails).
pub fn parse_google_messages(body: &str) -> Option<GoogleConv> {
    let mut parts = body.splitn(3, '|');
    let id = parts.next()?;
    let found = parts.next()? == "1";
    let rest = parts.next().unwrap_or("");
    if !safe_id(id) {
        return None;
    }
    let mut remaining = 32;
    let mut items: Vec<GoogleItem> = rest
        .split('\x1e')
        .filter_map(|rec| {
            let f: Vec<&str> = rec.split('\x1f').collect();
            if f.len() < 6 {
                return None;
            }
            let item = GoogleItem {
                divider: f[0] == "d",
                // "1" is sent by this account; a letter after it is the page's status mark.
                outgoing: f[1].starts_with('1'),
                status: match f[1] {
                    "1p" => signal::Status::Sending,
                    "1s" => signal::Status::Sent,
                    "1d" => signal::Status::Delivered,
                    "1r" => signal::Status::Read,
                    _ => signal::Status::None,
                },
                sender: f[2].trim().to_owned(),
                text: f[3].trim().to_owned(),
                time: f[4].trim().to_owned(),
                photos: if f[0] == "m" && f[5] == "Photo" {
                    let photos: Vec<_> = f.iter().skip(9).filter(|s| !s.is_empty() && s.len() <= 262144)
                        .take(remaining.min(8)).map(|s| crate::photo::Photo::new(s.as_bytes())).collect();
                    remaining -= photos.len();
                    photos
                } else { Vec::new() },
                media: f[5].trim().to_owned(),
                quote: f.get(6).map(|q| q.trim().to_owned()).unwrap_or_default(),
                key: f.get(7).map(|k| k.trim().to_owned()).filter(|k| safe_key(k)).unwrap_or_default(),
                reactions: f.get(8).map(|r| parse_reactions(r)).unwrap_or_default(),
            };
            (matches!(f[0], "d" | "m") && !(item.text.is_empty() && item.media.is_empty())).then_some(item)
        })
        .collect();
    // Google names the sender on the first of a run only; each message is to carry it.
    let mut last = String::new();
    for item in &mut items {
        if item.outgoing || item.divider {
            last.clear();
        } else if item.sender.is_empty() {
            item.sender.clone_from(&last);
        } else {
            last.clone_from(&item.sender);
        }
    }
    Some(GoogleConv { id: id.to_owned(), found, items })
}

fn parse_reactions(field: &str) -> Vec<(String, u32)> {
    field
        .split(',')
        .filter_map(|one| {
            let (emoji, count) = one.split_once('=')?;
            (!emoji.is_empty() && emoji.len() <= 40).then(|| (emoji.to_owned(), count.parse().unwrap_or(1)))
        })
        .take(12)
        .collect()
}

/// Google's conversation ids are plain letters, digits, '-' and '_'; anything else is refused
/// before it's put into a script or address.
pub fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() < 200 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A message key from the page is only kept if it's plain enough to hand back to a script.
fn safe_key(k: &str) -> bool {
    k.len() < 120 && k.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
}

pub fn has_edit(old: &GoogleConv, new: &GoogleConv) -> bool {
    old.id == new.id && new.items.iter().any(|item| {
        !item.key.is_empty() && !item.text.is_empty() && old.items.iter().any(|prev|
            !item.outgoing && prev.key == item.key && prev.outgoing == item.outgoing && !prev.text.is_empty() && prev.text != item.text)
    })
}

/// The open chat was read again and ends in a message from someone else that wasn't there
/// before. (Checking only the end keeps loading earlier messages from counting.)
pub fn has_new_incoming(old: &GoogleConv, new: &GoogleConv) -> bool {
    let same = |a: &GoogleItem, b: &GoogleItem| {
        if a.key.is_empty() || b.key.is_empty() { a.text == b.text && a.media == b.media } else { a.key == b.key }
    };
    let Some(last) = new.items.iter().rev().find(|i| !i.divider) else { return false };
    old.id == new.id && !last.outgoing && old.items.iter().any(|i| !i.divider)
        && !old.items.iter().any(|i| !i.divider && same(i, last))
}

pub fn within_minute(first: u64, next: u64) -> bool {
    next >= first && next - first <= 60_000
}

pub fn google_stamp(items: &[GoogleItem], i: usize) -> &str {
    fn clock(label: &str) -> Option<u64> {
        use chrono::Timelike;
        let label = label.trim().replace(['\u{202f}', '\u{a0}'], " ");
        ["%I:%M %p", "%I:%M%p", "%H:%M", "%H:%M:%S", "%I:%M:%S %p"]
            .iter().find_map(|fmt| NaiveTime::parse_from_str(&label, fmt).ok())
            .map(|t| u64::from(t.num_seconds_from_midnight()) * 1000)
    }
    let item = &items[i];
    if let Some(next) = items.get(i+1).filter(|n| !n.divider) {
        if clock(&item.time).zip(clock(&next.time)).is_some_and(|(a,b)| within_minute(a,b)) {
            return "";
        }
    }
    &item.time
}

pub fn merge(google: &[GoogleChat], signal: &[signal::Chat], now: DateTime<Local>) -> Vec<Row> {
    let mut rows = Vec::with_capacity(google.len() + signal.len());
    for g in google {
        // Pinned conversations can precede more recent activity.
        let t = parse_google_time(&g.time, now).unwrap_or(i64::MIN);
        rows.push(Row {
            source: Source::Messages,
            key: g.id.clone(),
            name: g.name.clone(),
            snippet: g.snippet.clone(),
            time_label: g.time.clone(),
            unread: u32::from(g.unread),
            group: false,
            archived: false,
            muted: false,
            sort_ms: t,
        });
    }
    for s in signal {
        rows.push(Row {
            source: Source::Signal,
            key: s.key.clone(),
            name: s.name.clone(),
            snippet: s.snippet.clone(),
            time_label: time_label(s.time_ms as i64, now),
            unread: s.unread,
            group: s.group,
            archived: s.archived,
            muted: s.muted,
            sort_ms: s.time_ms as i64,
        });
    }
    rows.sort_by(|a, b| b.sort_ms.cmp(&a.sort_ms));
    rows
}

/// Google's archived conversations, leaving out any the inbox lists too.
pub fn archived_rows(archived: &[GoogleChat], inbox: &[GoogleChat], now: DateTime<Local>) -> Vec<Row> {
    let only: Vec<GoogleChat> = archived.iter().filter(|a| !inbox.iter().any(|i| i.id == a.id)).cloned().collect();
    let mut rows = merge(&only, &[], now);
    rows.iter_mut().for_each(|r| r.archived = true);
    rows
}

/// Google's archived list gives its chats no ids; rows are marked with this instead.
pub const ARCHIVED: &str = "archived~";

/// A short time like Google shows: "10:42 AM" today, "Mon" this week, "Dec 3" earlier,
/// "12/3/24" before this year.
pub fn time_label(ms: i64, now: DateTime<Local>) -> String {
    let Some(t) = Local.timestamp_millis_opt(ms).single() else { return String::new() };
    let days = (now.date_naive() - t.date_naive()).num_days();
    if days <= 0 {
        t.format("%-I:%M %p").to_string()
    } else if days < 7 {
        t.format("%a").to_string()
    } else if t.year() == now.year() {
        t.format("%b %-d").to_string()
    } else {
        t.format("%-m/%-d/%y").to_string()
    }
}

fn at(date: NaiveDate, time: NaiveTime) -> Option<i64> {
    Local.from_local_datetime(&date.and_time(time)).earliest().map(|d| d.timestamp_millis())
}

/// Turns Google's time text into an approximate moment (milliseconds since 1970).
pub fn parse_google_time(text: &str, now: DateTime<Local>) -> Option<i64> {
    let s = text.trim().trim_start_matches('·').trim().replace(['\u{202f}', '\u{a0}'], " ").to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    let now_ms = now.timestamp_millis();
    let noon = NaiveTime::from_hms_opt(12, 0, 0)?;
    if s == "now" || s == "just now" {
        return Some(now_ms);
    }
    // "5 min", "5 mins", "2 hr", "3 hours"
    let mut parts = s.split_whitespace();
    if let (Some(n), Some(unit)) = (parts.next(), parts.next()) {
        if let Ok(n) = n.parse::<i64>() {
            if unit.starts_with("min") {
                return Some(now_ms - n * 60_000);
            }
            if unit.starts_with("hr") || unit.starts_with("hour") {
                return Some(now_ms - n * 3_600_000);
            }
        }
    }
    // "10:42 am", "22:15"
    for fmt in ["%I:%M %p", "%I:%M%p", "%H:%M"] {
        if let Ok(t) = NaiveTime::parse_from_str(&s, fmt) {
            let mut d = now.date_naive();
            if t.signed_duration_since(now.time()) > Duration::minutes(5) {
                d = d.pred_opt()?;
            }
            return at(d, t);
        }
    }
    if s == "yesterday" {
        return at(now.date_naive().pred_opt()?, noon);
    }
    let weekdays = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    if let Some(i) = weekdays.iter().position(|w| s.starts_with(w)) {
        if s.len() <= 9 && s.chars().all(|c| c.is_ascii_alphabetic()) {
            let today = now.weekday().num_days_from_monday() as i64;
            let mut back = (today - i as i64).rem_euclid(7);
            if back == 0 {
                back = 7;
            }
            return at(now.date_naive() - Duration::days(back), noon);
        }
    }
    // "dec 3", "3 dec"
    let year = now.year();
    for fmt in ["%b %d %Y", "%d %b %Y", "%B %d %Y", "%d %B %Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(&format!("{s} {year}"), fmt) {
            let d = if d > now.date_naive() { d.with_year(year - 1)? } else { d };
            return at(d, noon);
        }
    }
    // "12/3/24", "12/3/2024", "dec 3, 2023"
    for fmt in ["%m/%d/%y", "%m/%d/%Y", "%b %d, %Y", "%d/%m/%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(&s, fmt) {
            return at(d, noon);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_senders_run_of_group_messages_all_carry_the_name() {
        let m = |sent: &str, who: &str| format!("m\x1f{sent}\x1f{who}\x1fhi\x1f\x1f");
        let body = format!("17|1|{}", [m("0", "Ann"), m("0", ""), m("1", ""), m("0", ""), m("0", "Bob"), m("0", "")].join("\x1e"));
        let names: Vec<String> = parse_google_messages(&body).unwrap().items.into_iter().map(|i| i.sender).collect();
        assert_eq!(names, ["Ann", "Ann", "", "", "Bob", "Bob"]);
    }

    #[test]
    fn google_status_comes_with_the_sent_field() {
        let body = "c1|1|m\x1f1r\x1f\x1fa\x1f9:00 AM\x1f\x1f\x1fk1\x1em\x1f1d\x1f\x1fb\x1f\x1f\x1e\
                    m\x1f1s\x1f\x1fc\x1f\x1f\x1em\x1f1\x1f\x1fd\x1f\x1f\x1em\x1f0\x1f\x1fe\x1f\x1f\x1em\x1f1r\x1f\x1f\x1f\x1fPhoto\x1f\x1fk6\x1f\u{1F44D}=2,x\x1fAAAA";
        let c = parse_google_messages(body).unwrap();
        let got: Vec<_> = c.items.iter().map(|i| (i.outgoing, i.status)).collect();
        use signal::Status::*;
        assert_eq!(got, [(true, Read), (true, Delivered), (true, Sent), (true, None), (false, None), (true, Read)]);
        assert_eq!((c.items[5].key.as_str(), c.items[5].photos.len()), ("k6", 1));
        assert_eq!(c.items[5].reactions, [("\u{1F44D}".to_owned(), 2)]);
    }

    fn now() -> DateTime<Local> {
        // Wednesday 2026-12-23 15:00 local
        Local.with_ymd_and_hms(2026, 12, 23, 15, 0, 0).unwrap()
    }

    #[test]
    fn google_times_order() {
        let n = now();
        let t = |s: &str| parse_google_time(s, n).unwrap_or_else(|| panic!("{s}"));
        assert_eq!(t("Now"), n.timestamp_millis());
        assert!(t("5 min") > t("2:30 PM"));
        assert!(t("2:30 PM") > t("Yesterday"));
        assert!(t("Yesterday") > t("Mon"));
        assert!(t("Mon") > t("Dec 3"));
        assert!(t("Dec 3") > t("11/30/25"));
        assert_eq!(t("Dec 31"), at(NaiveDate::from_ymd_opt(2025, 12, 31).unwrap(), NaiveTime::from_hms_opt(12, 0, 0).unwrap()).unwrap());
        assert!(parse_google_time("", n).is_none());
        assert!(parse_google_time("Draft", n).is_none());
    }

    #[test]
    fn merged_newest_first() {
        let n = now();
        let g = vec![
            GoogleChat { id: "a".into(), name: "Ann".into(), snippet: "hi".into(), time: "2:50 PM".into(), unread: true },
            GoogleChat { id: "b".into(), name: "Bob".into(), snippet: "yo".into(), time: "Mon".into(), unread: false },
        ];
        let s = vec![signal::Chat {
            key: "c:x".into(),
            name: "Cat".into(),
            snippet: "hey".into(),
            time_ms: (n - Duration::hours(3)).timestamp_millis() as u64,
            ..Default::default()
        }];
        let rows = merge(&[g[1].clone(), g[0].clone()], &s, n);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Ann", "Cat", "Bob"]);
        assert_eq!(rows[0].unread, 1);
        assert_eq!(rows[1].source, Source::Signal);
    }

    #[test]
    fn filters_intersect_with_search() {
        let g = GoogleChat { id: "a".into(), name: "Ann".into(), snippet: "Trail".into(), time: "Mon".into(), unread: true };
        let s = signal::Chat { name: "Bob".into(), snippet: "TRAIL".into(), ..Default::default() };
        let rows = merge(&[g], &[s], now());
        let count = |filter: ChatFilter, needle: &str| rows.iter().filter(|r| filter.matches(r, needle)).count();
        assert_eq!(count(ChatFilter::All, "trail"), 2);
        assert_eq!(count(ChatFilter::Unread, ""), 1);
        assert_eq!(count(ChatFilter::Unread, "bob"), 0);
        assert_eq!(count(ChatFilter::Service(Source::Signal), "trail"), 1);
        assert_eq!(count(ChatFilter::Service(Source::Messages), "ann"), 1);
        assert_eq!(count(ChatFilter::Service(Source::Messages), "bob"), 0);
    }

    #[test]
    fn timestamps_end_each_run() {
        assert!(within_minute(1, 60001));
        assert!(!within_minute(1, 60002));
        assert!(!within_minute(2, 1));
        let mut items: Vec<_> = ["9:59 AM","10:00 AM","10:00 AM","10:02 AM","unknown"]
            .iter().map(|t| GoogleItem { time: t.to_string(), ..Default::default() }).collect();
        items[1].outgoing = true;
        assert_eq!((0..5).map(|i| google_stamp(&items,i)).collect::<Vec<_>>(), ["","","10:00 AM","10:02 AM","unknown"]);
        items[1].divider = true;
        assert_eq!(google_stamp(&items,0), "9:59 AM");
    }

    #[test]
    fn edit_requires_a_changed_message_in_the_same_chat() {
        let mut conv = GoogleConv { id: "chat".into(), found: true, items: vec![
            GoogleItem { key: "msg".into(), outgoing: false, text: "before".into(), ..Default::default() }
        ] };
        let old = conv.clone();
        conv.items[0].time = "now".into();
        assert!(!has_edit(&old, &conv));
        conv.items[0].text = "after".into();
        assert!(has_edit(&old, &conv));
        // Editing your own message never makes a chat unread.
        let (mut mine, mut after) = (old.clone(), conv.clone());
        mine.items[0].outgoing = true;
        after.items[0].outgoing = true;
        assert!(!has_edit(&mine, &after));
        conv.items[0].key = "new".into();
        assert!(!has_edit(&old, &conv));
        conv.items[0].key = "msg".into();
        conv.id = "other".into();
        assert!(!has_edit(&old, &conv));
    }

    #[test]
    fn only_a_new_last_message_from_someone_else_is_new() {
        let item = |key: &str, outgoing: bool| GoogleItem { key: key.into(), outgoing, text: key.into(), ..Default::default() };
        let conv = |items| GoogleConv { id: "chat".into(), found: true, items };
        let old = conv(vec![item("a", false)]);
        assert!(has_new_incoming(&old, &conv(vec![item("a", false), item("b", false)])));
        assert!(!has_new_incoming(&old, &conv(vec![item("a", false), item("b", true)])));
        assert!(!has_new_incoming(&old, &conv(vec![item("earlier", false), item("a", false)])));
        assert!(!has_new_incoming(&conv(vec![]), &old));
        let mut other = conv(vec![item("b", false)]);
        other.id = "other".into();
        assert!(!has_new_incoming(&old, &other));
    }

    #[test]
    fn archived_google_chats_are_marked_and_not_repeated() {
        let chat = |id: &str| GoogleChat { id: id.into(), name: id.into(), ..Default::default() };
        let rows = archived_rows(&[chat("old"), chat("back")], &[chat("back")], chrono::Local::now());
        assert_eq!(rows.iter().map(|r| (r.key.as_str(), r.archived)).collect::<Vec<_>>(), [("old", true)]);
    }

    #[test]
    fn report_parsing_and_ids() {
        let chats = parse_google_report("a1\x1fAnn\x1fhi\x1f2:50 PM\x1f1\x1e\x1f\x1f\x1f\x1f0\x1eb2\x1fBob\x1f\x1fMon\x1f0");
        assert_eq!(chats.len(), 2);
        assert!(chats[0].unread && !chats[1].unread);
        assert!(safe_id("abc-123_X"));
        assert!(!safe_id("a'b") && !safe_id(""));
    }

    #[test]
    fn prompt_report() {
        let q = parse_google_prompt("Block?\x1eNo more messages.\x1eCancel\x1fOK\x1eReport spam\x1f1").unwrap();
        assert_eq!((q.title.as_str(), q.text.as_str()), ("Block?", "No more messages."));
        assert_eq!(q.buttons, ["Cancel", "OK"]);
        assert_eq!(q.checks, [("Report spam".to_owned(), true)]);
        assert!(parse_google_prompt("Block?\x1etext\x1e").is_none());
    }

    #[test]
    fn conversation_report() {
        let c = parse_google_messages(
            "c1|1|d\x1f0\x1f\x1fToday\x1f\x1f\x1em\x1f0\x1fAnn\x1fHi | there\nsecond line\x1f9:45 AM\x1f\x1em\x1f1\x1f\x1f\x1f\x1fPhoto\x1em\x1f1\x1f\x1f\x1f\x1f\x1ebad",
        )
        .unwrap();
        assert_eq!(c.id, "c1");
        assert!(c.found);
        assert_eq!(c.items.len(), 3);
        assert!(c.items[0].divider && c.items[0].text == "Today");
        assert_eq!(c.items[1].text, "Hi | there\nsecond line");
        assert!(!c.items[1].outgoing && c.items[1].sender == "Ann" && c.items[1].time == "9:45 AM");
        assert!(c.items[2].outgoing && c.items[2].media == "Photo");
        assert!(!parse_google_messages("x1|0|").unwrap().found);
        // Newer reports add the quoted message and the message's key.
        let r = parse_google_messages("c1|1|m\x1f1\x1f\x1fSure\x1f9:46 AM\x1f\x1fAnn: Lunch?\x1fmsg-42\x1em\x1f0\x1f\x1fx\x1f\x1f\x1f\x1fbad key'").unwrap();
        assert_eq!((r.items[0].quote.as_str(), r.items[0].key.as_str()), ("Ann: Lunch?", "msg-42"));
        assert_eq!(r.items[1].key, "");
        assert!(parse_google_messages("bad'id|1|").is_none());
    }
}
