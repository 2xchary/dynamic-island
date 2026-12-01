// What is going on on GitHub, for the Create page. It asks the `gh` command line tool
// (already signed in) every few minutes on a background thread, so drawing never waits.
// Nothing is changed on GitHub: it only reads.

use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const QUERY: &str = r#"query {
  prs: search(query: "is:open is:pr author:@me archived:false", type: ISSUE, first: 1) { issueCount }
  reviews: search(query: "is:open is:pr review-requested:@me archived:false", type: ISSUE, first: 1) { issueCount }
  issues: search(query: "is:open is:issue assignee:@me archived:false", type: ISSUE, first: 1) { issueCount }
  feed: search(query: "is:open involves:@me archived:false sort:updated-desc", type: ISSUE, first: 4) {
    nodes {
      ... on PullRequest { __typename number title url isDraft updatedAt repository { name }
        commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } }
      ... on Issue { __typename number title url updatedAt repository { name } }
    }
  }
  viewer { repositories(first: 2, orderBy: {field: PUSHED_AT, direction: DESC}, ownerAffiliations: [OWNER, COLLABORATOR]) { nodes { name url pushedAt } } }
}"#;

// One tab-separated line per thing, so no JSON reader is needed here.
const SHAPE: &str = r#""counts\t\(.data.prs.issueCount)\t\(.data.reviews.issueCount)\t\(.data.issues.issueCount)", (.data.feed.nodes[] | "item\t\(.__typename)\t\(.repository.name)\t\(.number)\t\(.updatedAt)\t\(.isDraft // false)\t\(.commits.nodes[0].commit.statusCheckRollup.state // "")\t\(.url)\t\(.title)"), (.data.viewer.repositories.nodes[] | "repo\t\(.name)\t\(.pushedAt)\t\(.url)")"#;

const EVERY: Duration = Duration::from_secs(180);

#[derive(Clone, Copy, PartialEq)]
pub enum Check { None, Passing, Failing, Running }

#[derive(Clone)]
pub struct Item {
    pub pull: bool, // a pull request, otherwise an issue
    pub repo: String,
    pub number: u32,
    pub updated: u64, // seconds since 1970
    pub draft: bool,
    pub check: Check,
    pub url: String,
    pub title: String,
}

#[derive(Clone)]
pub struct Repo { pub name: String, pub pushed: u64, pub url: String }

#[derive(Clone, Default)]
pub struct Feed {
    pub prs: u32,
    pub reviews: u32,
    pub issues: u32,
    pub items: Vec<Item>,
    pub repos: Vec<Repo>,
    pub problem: Option<String>, // why nothing could be read
    pub read: bool,              // false until the first answer arrives
    pub round: u32,              // goes up with every answer, so a change is easy to notice
}

pub type Shared = Arc<Mutex<Feed>>;

/// Starts the background reader and hands back what it last read.
pub fn start() -> Shared {
    let shared: Shared = Default::default();
    let writer = shared.clone();
    std::thread::spawn(move || for round in 1.. {
        let mut feed = fetch();
        feed.round = round;
        if let Ok(mut slot) = writer.lock() {
            // keep the last good list if one read fails
            if feed.problem.is_none() || !slot.read || slot.problem.is_some() {
                *slot = feed;
            }
        }
        std::thread::sleep(EVERY);
    });
    shared
}

pub fn fetch() -> Feed {
    let output = Command::new("gh")
        .args(["api", "graphql", "-f", &format!("query={QUERY}"), "--jq", SHAPE])
        .creation_flags(0x0800_0000) // no console window
        .output();
    let mut feed = Feed { read: true, ..Default::default() };
    let output = match output {
        Ok(o) if o.status.success() => o,
        Ok(_) => {
            feed.problem = Some("gh could not reach GitHub".into());
            return feed;
        }
        Err(_) => {
            feed.problem = Some("gh is not installed".into());
            return feed;
        }
    };
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let part: Vec<&str> = line.split('\t').collect();
        match part.as_slice() {
            ["counts", prs, reviews, issues] => {
                feed.prs = prs.parse().unwrap_or(0);
                feed.reviews = reviews.parse().unwrap_or(0);
                feed.issues = issues.parse().unwrap_or(0);
            }
            ["item", kind, repo, number, updated, draft, check, url, title @ ..] => feed.items.push(Item {
                pull: *kind == "PullRequest",
                repo: repo.to_string(),
                number: number.parse().unwrap_or(0),
                updated: seconds(updated),
                draft: *draft == "true",
                check: match *check {
                    "SUCCESS" => Check::Passing,
                    "FAILURE" | "ERROR" => Check::Failing,
                    "PENDING" | "EXPECTED" => Check::Running,
                    _ => Check::None,
                },
                url: url.to_string(),
                title: title.join("\t"),
            }),
            ["repo", name, pushed, url] => feed.repos.push(Repo { name: name.to_string(), pushed: seconds(pushed), url: url.to_string() }),
            _ => {}
        }
    }
    feed
}

/// "2026-11-26T02:59:07Z" as seconds since 1970.
fn seconds(text: &str) -> u64 {
    let n = |range: std::ops::Range<usize>| text.get(range).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let days = days_from_civil(n(0..4), n(5..7), n(8..10));
    (days * 86400 + n(11..13) * 3600 + n(14..16) * 60 + n(17..19)).max(0) as u64
}

/// Days from 1970-01-01 to a date (proleptic Gregorian calendar).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// "now", "5m", "3h", "2d": how long ago.
pub fn ago(then: u64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    match now.saturating_sub(then) / 60 {
        0 => "now".into(),
        m @ 1..=59 => format!("{m}m"),
        m @ 60..=1439 => format!("{}h", m / 60),
        m => format!("{}d", m / 1440),
    }
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(window: isize, verb: *const u16, file: *const u16, parameters: *const u16, folder: *const u16, show: i32) -> isize;
}

/// Opens a web page in the usual browser.
pub fn open(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, page) = (wide("open"), wide(url));
    let result = unsafe { ShellExecuteW(0, verb.as_ptr(), page.as_ptr(), std::ptr::null(), std::ptr::null(), 1) };
    println!("open {url}: {result}");
}
