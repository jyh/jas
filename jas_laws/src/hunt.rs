//! The hunt: many seeds on several threads, and what they found together.
//!
//! A panic is caught inside the hunt. A drawing that never ends, or runs out of
//! stack, takes the whole program with it; so the hunt runs in a child process,
//! which writes down the seed that each thread is at. A child gets a portion of
//! the seeds. When it dies, the parent asks the seeds that were being tried one
//! by one, in a child each, and then the portion again without the deadly ones.

use crate::case::{Plan, ask};
use crate::found::{Break, CIRCUMSTANCES, Found};
use crate::known::Entry;
use crate::shrink::{shrink, weight};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How many seconds one drawing may take. Few take a tenth of one; a machine
/// that is slow or busy still gets there, and a person has long given up.
pub const ENDLESS: u64 = 15;
/// The child's exit code when a drawing took longer.
const ENDLESS_CODE: i32 = 3;
/// Deep drawings need stack; the browser gives the app 1 MB.
const STACK: usize = 16 << 20;

/// One kind of break: the same law broken in the same words.
#[derive(Clone)]
pub struct Kind {
    pub law: String,
    pub what: String,
    pub detail: String,
    pub circumstances: Vec<String>,
    pub times: u64,
    /// The seed with the smallest case.
    pub seed: u64,
    pub case: Value,
    /// The bugs of `KNOWN.tsv` that cover it.
    pub bug: Option<String>,
}

#[derive(Default)]
pub struct Result {
    pub drawings: u64,
    pub seconds: f64,
    pub asked: BTreeMap<String, u64>,
    pub kinds: Vec<Kind>,
    /// The seed that took longest, and how many seconds.
    pub slowest: (u64, f64),
    /// The program died too often; the run is no good whatever it found.
    pub given_up: bool,
}

pub struct Hunt {
    pub first: u64,
    /// No seed is begun after this many or after this time.
    pub count: u64,
    pub time: Duration,
    pub threads: usize,
    /// These are known to kill the program.
    pub skip: Vec<u64>,
    /// Where the threads write the seed they are at.
    pub folder: PathBuf,
}

/// What the threads bring together.
#[derive(Default)]
struct Sum {
    asked: BTreeMap<String, u64>,
    kinds: BTreeMap<(String, String, Option<String>), Kind>,
    drawings: u64,
    slowest: (u64, f64),
}

impl Hunt {
    /// Runs in this process.
    pub fn run(&self, known: &[Entry]) -> Result {
        let start = Instant::now();
        let next = AtomicU64::new(self.first);
        let all: Mutex<Sum> = Mutex::default();
        let _ = std::fs::create_dir_all(&self.folder);
        std::thread::scope(|scope| {
            for thread in 0..self.threads {
                let (next, all) = (&next, &all);
                let work = move || {
                    let at = Marker::new(Some(self.folder.join(format!("thread-{thread}"))), ENDLESS);
                    loop {
                        let seed = next.fetch_add(1, Ordering::Relaxed);
                        if seed >= self.first + self.count || start.elapsed() >= self.time {
                            break;
                        }
                        if self.skip.contains(&seed) {
                            continue;
                        }
                        at.begin(seed);
                        let mut found = Found::default();
                        let began = Instant::now();
                        let case = Plan::of(seed).run(&mut found, &mut |_| {});
                        let seconds = began.elapsed().as_secs_f64();
                        at.end();
                        let mut all = all.lock().unwrap();
                        if seconds > all.slowest.1 {
                            all.slowest = (seed, seconds);
                        }
                        collect(seed, case, found, known, &mut all);
                    }
                };
                std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, work).expect("a thread");
            }
        });
        let sum = all.into_inner().unwrap();
        Result {
            drawings: sum.drawings,
            seconds: start.elapsed().as_secs_f64(),
            asked: sum.asked,
            kinds: sum.kinds.into_values().collect(),
            slowest: sum.slowest,
            given_up: false,
        }
    }
}

fn collect(seed: u64, case: Value, found: Found, known: &[Entry], all: &mut Sum) {
    all.drawings += 1;
    for (question, n) in found.asked {
        *all.asked.entry(question).or_default() += n;
    }
    for b in found.breaks {
        let bug = known.iter().find(|e| e.covers(&b)).map(|e| e.bug.clone());
        let Break { law, what, detail, circumstances } = b;
        let key = (law.to_string(), what.clone(), bug.clone());
        let new = || Kind {
            law: law.into(),
            what,
            detail,
            circumstances: circumstances.iter().map(|c| c.to_string()).collect(),
            times: 0,
            seed,
            case: case.clone(),
            bug,
        };
        match all.kinds.get_mut(&key) {
            // The smallest, and of those as small the first: so the order of the threads does not matter.
            Some(kind) if (weight(&case), seed) >= (weight(&kind.case), kind.seed) => kind.times += 1,
            Some(kind) => *kind = Kind { times: kind.times + 1, ..new() },
            None => {
                all.kinds.insert(key, Kind { times: 1, ..new() });
            }
        }
    }
}

/// Tells the parent and the watch what a thread is at.
struct Marker {
    /// Where the parent reads the seed, if one does.
    file: Option<PathBuf>,
    began: std::sync::Arc<Mutex<Option<Instant>>>,
}

impl Marker {
    fn new(file: Option<PathBuf>, seconds: u64) -> Self {
        let began: std::sync::Arc<Mutex<Option<Instant>>> = Default::default();
        let watched = std::sync::Arc::downgrade(&began);
        std::thread::spawn(move || {
            while let Some(began) = watched.upgrade() {
                if began.lock().unwrap().is_some_and(|t| t.elapsed().as_secs() >= seconds) {
                    std::process::exit(ENDLESS_CODE);
                }
                drop(began);
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        Marker { file, began }
    }
    fn begin(&self, seed: u64) {
        let _ = self.file.as_ref().map(|file| std::fs::write(file, seed.to_string()));
        *self.began.lock().unwrap() = Some(Instant::now());
    }
    fn end(&self) {
        let _ = self.file.as_ref().map(std::fs::remove_file);
        *self.began.lock().unwrap() = None;
    }
}

/// The seeds at which the threads of a dead child were.
pub fn left_behind(folder: &Path) -> Vec<u64> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path());
    let marks = files.filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("thread-")));
    let mut seeds: Vec<u64> = marks
        .filter_map(|p| {
            let seed = std::fs::read_to_string(&p).ok()?.parse().ok();
            let _ = std::fs::remove_file(&p);
            seed
        })
        .collect();
    seeds.sort();
    seeds
}

// ---- cases that take the program with them ------------------------------------------------

const DOES_NOT_END: &str = "it does not end";
const IS_GONE: &str = "the program is gone: out of stack, or stopped by the system";

/// How a child that asked one case came to its end, if not well.
pub fn end_of_child(arguments: &[&str]) -> Option<&'static str> {
    let program = std::env::current_exe().expect("this program");
    let mut command = Command::new(program);
    command.args(arguments).stdout(Stdio::null()).stderr(Stdio::null());
    match command.status() {
        Ok(status) if status.code() == Some(ENDLESS_CODE) => Some(DOES_NOT_END),
        Ok(status) if status.code().is_some_and(|c| c < 100) => None,
        _ => Some(IS_GONE),
    }
}

/// What was special in a case that did not come back, before its last step and
/// after it. A child says it, for the steps may not come back there either.
pub fn at_the_end(file: &Path) -> Vec<&'static str> {
    let program = std::env::current_exe().expect("this program");
    let said = Command::new(program).arg("before").arg(file).stderr(Stdio::null()).output();
    let said = said.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    CIRCUMSTANCES.iter().map(|(name, _)| *name).filter(|name| said.lines().any(|l| l == *name)).collect()
}

/// Runs `work` and leaves the process when it takes too long.
pub fn in_time<T>(seconds: u64, work: impl FnOnce() -> T + Send) -> T
where
    T: Send,
{
    std::thread::scope(|scope| {
        let work = move || {
            let marker = Marker::new(None, seconds);
            marker.begin(0);
            let result = work();
            marker.end();
            result
        };
        let hand = std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, work).expect("a thread");
        hand.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

/// A smaller case that brings its process to the same end. Each question costs
/// a process, and one that does not end some seconds.
fn small_and_deadly(case: &Value, end: &str, file: &Path, tries: usize) -> Value {
    shrink(case, tries, |case| {
        let _ = std::fs::write(file, case.to_string());
        // Not the whole time for each: a drawing takes some milliseconds.
        end_of_child(&["case", &file.to_string_lossy(), "--endless", "2"]) == Some(end)
    })
}

/// If the case in this file kills its process: how, and a smaller one.
pub fn small_if_deadly(file: &Path, case: &Value) -> Option<(&'static str, Value)> {
    let end = end_of_child(&["case", &file.to_string_lossy()])?;
    let part = file.with_extension("part");
    let small = small_and_deadly(case, end, &part, 2000);
    let _ = std::fs::remove_file(&part);
    Some((end, small))
}

/// The break of a seed that kills its process, with its case made smaller.
pub fn deadly(seed: u64, known: &[Entry], folder: &Path) -> Option<Kind> {
    let file = folder.join(format!("deadly-{seed}.json"));
    let name = file.to_string_lossy().to_string();
    let end = end_of_child(&["remake", &seed.to_string(), &name]);
    let case = std::fs::read_to_string(&file).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let kind = end.zip(case).map(|(end, case)| {
        let case = small_and_deadly(&case, end, &file, if end == DOES_NOT_END { 40 } else { 600 });
        let _ = std::fs::write(&file, case.to_string());
        let circumstances = at_the_end(&file);
        let the_break = Break { law: "no crash", what: end.into(), detail: String::new(), circumstances };
        let bug = known.iter().find(|e| e.covers(&the_break)).map(|e| e.bug.clone());
        let circumstances = the_break.circumstances.iter().map(|c| c.to_string()).collect();
        Kind {
            law: the_break.law.into(),
            what: the_break.what,
            detail: the_break.detail,
            circumstances,
            times: 1,
            seed,
            case,
            bug,
        }
    });
    let _ = std::fs::remove_file(&file);
    kind
}

// ---- making the finds small -----------------------------------------------------------------

/// Makes the case of every kind smaller, on several threads, for as long as
/// `time` lasts. A smaller case must not be covered by the list of known ones.
/// Those that kill the program are small already ([`deadly`]) and are not asked
/// here. A smaller case that does so ends this process; `on_change` gets all
/// kinds after each one that is done, so that no more than the last is lost.
pub fn make_small(
    kinds: &mut [Kind],
    known: &[Entry],
    threads: usize,
    time: Duration,
    folder: &Path,
    on_change: &(dyn Fn(&[Kind]) + Sync),
) {
    let end = Instant::now() + time;
    let is_open = |k: &Kind| k.bug.is_none() && k.what != DOES_NOT_END && k.what != IS_GONE;
    let open: Vec<usize> = (0..kinds.len()).rev().filter(|i| is_open(&kinds[*i])).collect();
    let (open, all) = (Mutex::new(open), Mutex::new(kinds));
    std::thread::scope(|scope| {
        for thread in 0..threads {
            let (open, all) = (&open, &all);
            let work = move || {
                let at = Marker::new(Some(folder.join(format!("thread-{thread}"))), ENDLESS);
                loop {
                    let Some(i) = open.lock().unwrap().pop() else { break };
                    let mut kind = all.lock().unwrap()[i].clone();
                    let find = |case: &Value| {
                        let mut found = Found::default();
                        at.begin(i as u64);
                        ask(case, &mut found);
                        at.end();
                        let same = |b: &Break| b.law == kind.law && b.what == kind.what;
                        found.breaks.into_iter().find(|b| same(b) && !known.iter().any(|e| e.covers(b)))
                    };
                    let small = shrink(&kind.case, usize::MAX, |c| Instant::now() < end && find(c).is_some());
                    if let Some(b) = find(&small) {
                        kind.detail = b.detail;
                        kind.circumstances = b.circumstances.iter().map(|c| c.to_string()).collect();
                    }
                    kind.case = small;
                    let mut all = all.lock().unwrap();
                    all[i] = kind;
                    on_change(&all);
                }
            };
            std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, work).expect("a thread");
        }
    });
}

// ---- from the child to the parent ---------------------------------------------------------------

impl Result {
    pub fn to_json(&self) -> Value {
        self.with_kinds(&self.kinds)
    }

    /// The same with other kinds.
    pub fn with_kinds(&self, kinds: &[Kind]) -> Value {
        let kinds: Vec<Value> = kinds
            .iter()
            .map(|k| {
                json!({
                    "law": k.law, "what": k.what, "detail": k.detail, "circumstances": k.circumstances,
                    "times": k.times, "seed": k.seed, "case": k.case, "bug": k.bug
                })
            })
            .collect();
        json!({"drawings": self.drawings, "seconds": self.seconds, "asked": self.asked, "kinds": kinds, "slowest": self.slowest,
               "given_up": self.given_up})
    }

    pub fn from_json(value: &Value) -> Option<Self> {
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let kinds = value["kinds"].as_array()?.iter().map(|k| {
            Some(Kind {
                law: text(&k["law"]),
                what: text(&k["what"]),
                detail: text(&k["detail"]),
                circumstances: serde_json::from_value(k["circumstances"].clone()).ok()?,
                times: k["times"].as_u64()?,
                seed: k["seed"].as_u64()?,
                case: k["case"].clone(),
                bug: k["bug"].as_str().map(String::from),
            })
        });
        Some(Result {
            drawings: value["drawings"].as_u64()?,
            seconds: value["seconds"].as_f64()?,
            asked: serde_json::from_value(value["asked"].clone()).ok()?,
            kinds: kinds.collect::<Option<_>>()?,
            slowest: serde_json::from_value(value["slowest"].clone()).ok()?,
            given_up: value["given_up"].as_bool()?,
        })
    }

    /// Takes in what another run found.
    pub fn add(&mut self, other: Result) {
        self.drawings += other.drawings;
        self.seconds += other.seconds;
        if other.slowest.1 > self.slowest.1 {
            self.slowest = other.slowest;
        }
        for (question, n) in other.asked {
            *self.asked.entry(question).or_default() += n;
        }
        for kind in other.kinds {
            let same = |k: &&mut Kind| k.law == kind.law && k.what == kind.what && k.bug == kind.bug;
            match self.kinds.iter_mut().find(same) {
                Some(old) => {
                    let times = old.times + kind.times;
                    if weight(&kind.case) < weight(&old.case) {
                        *old = kind;
                    }
                    old.times = times;
                }
                None => self.kinds.push(kind),
            }
        }
    }
}
