//! Random drawings and random edits, held against the laws of jas. README.md
//! says what a law is, how to add one, and how to see a finding again.

mod case;
mod colours;
mod compare;
mod deed;
mod drawing;
mod fields;
mod found;
mod hunt;
mod known;
mod laws;
mod make_drawing;
mod make_shapes;
mod make_steps;
mod on_page;
mod random;
mod report;
mod run;
mod saved_form;
mod shrink;

use case::{Plan, ask};
use found::Found;
use hunt::{Hunt, Result as Hunted};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

const USAGE: &str = "\
jas_laws change                       the run with every change: fixed cases, then 3000 drawings from a fixed seed
jas_laws night [--minutes 30] [--seed N]
                                      as many drawings as fit into the time, from a new seed
jas_laws seed N                       makes the drawing of one seed again, and says what breaks
jas_laws case FILE                    asks the laws of a case
jas_laws show FILE                    the case, with the drawing after every step
jas_laws small FILE                   makes a case smaller, for its first new break
jas_laws fields                       the fields that a comparison does not see

--count N, --threads N and --out FOLDER (found/) go with the first two; --deeds prints what was done how often.";

/// The seed of the run with every change. Its drawings are the same each time,
/// so a change that turns the run red has done it.
const FIXED_SEED: u64 = 1;
const DRAWINGS: u64 = 3000;

struct Arguments(Vec<String>);

impl Arguments {
    fn text(&self, name: &str) -> Option<&str> {
        self.0.iter().position(|a| a == name).and_then(|i| self.0.get(i + 1)).map(|s| s.as_str())
    }
    fn number(&self, name: &str, otherwise: u64) -> Result<u64, String> {
        match self.text(name) {
            None => Ok(otherwise),
            Some(text) => text.parse().map_err(|_| format!("{name} wants a number, not {text:?}")),
        }
    }
    fn at(&self, i: usize) -> Result<&str, String> {
        self.0.get(i).map(|s| s.as_str()).ok_or(USAGE.to_string())
    }
}

fn main() -> ExitCode {
    case::keep_panics();
    let arguments = Arguments(std::env::args().skip(1).collect());
    let done = match arguments.at(0).unwrap_or("") {
        "change" => change(&arguments),
        "night" => night(&arguments),
        "seed" => arguments.at(1).and_then(|n| n.parse().map_err(|_| USAGE.to_string())).and_then(seed),
        "case" => arguments.at(1).and_then(|f| case(Path::new(f), arguments.number("--endless", hunt::ENDLESS)?)),
        "show" => arguments.at(1).and_then(|f| show(Path::new(f))),
        "small" => arguments.at(1).and_then(|f| small(Path::new(f))),
        "fields" => {
            fields::print_unseen(400);
            Ok(true)
        }
        // Only for this program itself: see hunt.rs.
        "child" => child(&arguments),
        "smaller" => smaller(&arguments),
        "remake" => remake(&arguments),
        "before" => arguments.at(1).and_then(|f| before(Path::new(f))),
        _ => Err(USAGE.to_string()),
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

// ---- the two runs -----------------------------------------------------------------------

/// Green when every known break is still there, every mended one still mended,
/// and nothing new is found.
fn change(arguments: &Arguments) -> Result<bool, String> {
    let entries = known::list()?;
    let wrong = known::check(&entries);
    println!(
        "{} known breaks and {} mended ones asked: {}",
        entries.len(),
        known::cases("mended").len(),
        if wrong.is_empty() { "all as written".to_string() } else { format!("{} WRONG", wrong.len()) }
    );
    wrong.iter().for_each(|w| println!("  {w}"));
    let first = arguments.number("--seed", FIXED_SEED)?;
    let count = arguments.number("--count", DRAWINGS)?;
    // The time is only a last stop: the run ends by its count.
    let new = hunt_and_report(first, count, Duration::from_secs(3600), Duration::from_secs(60), arguments)?;
    Ok(wrong.is_empty() && new == 0)
}

fn night(arguments: &Arguments) -> Result<bool, String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // Far from each other, so that no two nights try the same drawings.
    let first = arguments.number("--seed", now * 1_000_000)?;
    let time = Duration::from_secs(60 * arguments.number("--minutes", 30)?);
    println!("the first seed is {first}");
    let new = hunt_and_report(first, arguments.number("--count", u64::MAX - first)?, time, time / 5, arguments)?;
    Ok(new == 0)
}

/// How many kinds of new breaks there are.
fn hunt_and_report(
    first: u64,
    count: u64,
    time: Duration,
    time_to_shrink: Duration,
    arguments: &Arguments,
) -> Result<usize, String> {
    let folder = PathBuf::from(arguments.text("--out").unwrap_or("found"));
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    report::clear(&folder);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get() as u64);
    let threads = arguments.number("--threads", threads)?.max(1);
    let mut result = supervised(first, count, time, threads, &folder)?;
    result.kinds.sort_by(|a, b| (&a.bug, &a.law, &a.what).cmp(&(&b.bug, &b.law, &b.what)));
    make_small(&mut result, threads, time_to_shrink, &folder)?;
    report::print(&result);
    if arguments.0.iter().any(|a| a == "--deeds") {
        report::print_deeds(&result);
    }
    let new = result.kinds.iter().filter(|k| k.bug.is_none()).count();
    if new > 0 {
        let commit = std::env::var("GITHUB_SHA").unwrap_or("of this folder".into());
        report::write(&result, &folder, &commit).map_err(|e| format!("{}: {e}", folder.display()))?;
        println!("\nThe smallest drawings and a text for each are in {}/REPORT.md", folder.display());
    }
    // A run that tried nothing says nothing.
    if result.drawings == 0 || result.given_up {
        return Err("the run did not try what it should".into());
    }
    Ok(new)
}

/// The hunt in child processes, a portion of the seeds in each. One that dies
/// names the seeds it was at, and the portion is asked again without the deadly.
fn supervised(first: u64, count: u64, time: Duration, threads: u64, folder: &Path) -> Result<Hunted, String> {
    const PORTION: u64 = 20_000;
    const MOST_DEATHS: usize = 5;
    let start = Instant::now();
    let (mut all, mut skip) = (Hunted::default(), vec![]);
    let (mut next, end) = (first, first + count);
    let known = known::list()?;
    let mut deaths = 0;
    while next < end {
        let left = time.saturating_sub(start.elapsed()).as_secs();
        if left == 0 {
            break;
        }
        let portion = PORTION.min(end - next);
        let answer = folder.join("child.json");
        let _ = std::fs::remove_file(&answer);
        hunt::left_behind(folder);
        let status = own_child("child", folder)?
            .args(["--seed", &next.to_string(), "--count", &portion.to_string()])
            .args(["--seconds", &left.to_string(), "--threads", &threads.to_string()])
            .args(["--skip", &serde_json::json!(skip).to_string()])
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            let text = std::fs::read_to_string(&answer).map_err(|e| e.to_string())?;
            let part = serde_json::from_str(&text).ok().as_ref().and_then(Hunted::from_json);
            all.add(part.ok_or("the child said nothing that can be read")?);
            let _ = std::fs::remove_file(&answer);
            next += portion;
            continue;
        }
        let seeds = hunt::left_behind(folder);
        println!("the hunt died ({status}) at the seeds {seeds:?}; they are asked one by one");
        let deadly: Vec<_> = seeds.iter().filter_map(|s| hunt::deadly(*s, &known, folder)).collect();
        if deadly.is_empty() {
            println!("none of them does it again; the machine was busy, or it takes several at once");
        }
        skip.extend(deadly.iter().map(|k| k.seed));
        all.add(Hunted { drawings: deadly.len() as u64, kinds: deadly, ..Default::default() });
        deaths += 1;
        if deaths == MOST_DEATHS {
            println!("the hunt died {deaths} times and is given up");
            all.given_up = true;
            break;
        }
    }
    all.seconds = start.elapsed().as_secs_f64();
    Ok(all)
}

/// This program again. What the app has to say goes into a file.
fn own_child(command: &str, folder: &Path) -> Result<Command, String> {
    let log = std::fs::File::create(folder.join("app.log")).map_err(|e| e.to_string())?;
    let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    child.arg(command).arg("--out").arg(folder).stderr(log);
    Ok(child)
}

/// Also in a child, for a smaller case can kill the program where the first did
/// not. Then those that were not done stay as they are.
fn make_small(result: &mut Hunted, threads: u64, time: Duration, folder: &Path) -> Result<(), String> {
    if result.kinds.iter().all(|k| k.bug.is_some()) {
        return Ok(());
    }
    let file = folder.join("kinds.json");
    std::fs::write(&file, result.to_json().to_string()).map_err(|e| e.to_string())?;
    let status = own_child("smaller", folder)?
        .args(["--seconds", &time.as_secs().to_string(), "--threads", &threads.to_string()])
        .status()
        .map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let _ = std::fs::remove_file(&file);
    hunt::left_behind(folder);
    if !status.success() {
        println!("not all cases could be made smaller ({status})");
    }
    if let Some(small) = serde_json::from_str(&text).ok().as_ref().and_then(Hunted::from_json) {
        *result = small;
    }
    Ok(())
}

fn smaller(arguments: &Arguments) -> Result<bool, String> {
    let file = PathBuf::from(arguments.text("--out").unwrap_or("found")).join("kinds.json");
    let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
    let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let result = Hunted::from_json(&value).ok_or("no kinds to make smaller")?;
    let mut kinds = result.kinds.clone();
    // First beside it, so that a process that ends just then leaves a whole file.
    let write = |kinds: &[hunt::Kind]| {
        let part = file.with_extension("part");
        let _ = std::fs::write(&part, result.with_kinds(kinds).to_string());
        let _ = std::fs::rename(&part, &file);
    };
    let time = Duration::from_secs(arguments.number("--seconds", 60)?);
    let folder = file.parent().unwrap();
    hunt::make_small(&mut kinds, &known::list()?, arguments.number("--threads", 4)? as usize, time, folder, &write);
    Ok(true)
}

fn before(file: &Path) -> Result<bool, String> {
    let case = known::read_case(file)?;
    // Said at once: the last step may not come back.
    let mut say = |special: Vec<&str>| special.iter().for_each(|name| println!("{name}"));
    hunt::in_time(hunt::ENDLESS, || case::circumstances_at_the_end(&case, &mut say));
    Ok(true)
}

fn child(arguments: &Arguments) -> Result<bool, String> {
    let folder = PathBuf::from(arguments.text("--out").unwrap_or("found"));
    let hunt = Hunt {
        first: arguments.number("--seed", FIXED_SEED)?,
        count: arguments.number("--count", DRAWINGS)?,
        time: Duration::from_secs(arguments.number("--seconds", 60)?),
        threads: arguments.number("--threads", 4)? as usize,
        skip: serde_json::from_str(arguments.text("--skip").unwrap_or("[]")).map_err(|e| e.to_string())?,
        folder: folder.clone(),
    };
    let result = hunt.run(&known::list()?);
    std::fs::write(folder.join("child.json"), result.to_json().to_string()).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Makes a seed's case and writes it down before each step, so that a step
/// which kills the program is in the file.
fn remake(arguments: &Arguments) -> Result<bool, String> {
    let seed: u64 = arguments.at(1)?.parse().map_err(|_| USAGE.to_string())?;
    let file = arguments.at(2)?;
    hunt::in_time(hunt::ENDLESS, || {
        let mut write = |case: &Value| {
            let _ = std::fs::write(file, case.to_string());
        };
        let case = Plan::of(seed).run(&mut Found::default(), &mut write);
        write(&case);
    });
    Ok(true)
}

// ---- one case ---------------------------------------------------------------------------

/// Prints what breaks; true when nothing new does.
fn say(found: &Found, entries: &[known::Entry]) -> bool {
    let mut new = 0;
    for b in &found.breaks {
        let bug = entries.iter().find(|e| e.covers(b)).map(|e| e.bug.as_str());
        new += usize::from(bug.is_none());
        println!("{}: {}: {}\n  {}", bug.unwrap_or("NEW"), b.law, b.what, b.detail);
        if !b.circumstances.is_empty() {
            println!("  in the drawing: {}", b.circumstances.join("; "));
        }
    }
    if found.breaks.is_empty() {
        println!("no law is broken");
    }
    new == 0
}

fn seed(seed: u64) -> Result<bool, String> {
    let (case, found) = hunt::in_time(hunt::ENDLESS, || {
        let mut found = Found::default();
        (Plan::of(seed).run(&mut found, &mut |_| {}), found)
    });
    let file = format!("found/seed-{seed}.json");
    std::fs::create_dir_all("found").map_err(|e| e.to_string())?;
    std::fs::write(&file, serde_json::to_string_pretty(&case).unwrap() + "\n").map_err(|e| e.to_string())?;
    println!("the case is in {file}");
    Ok(say(&found, &known::list()?))
}

fn case(file: &Path, seconds: u64) -> Result<bool, String> {
    let case = known::read_case(file)?;
    let found = hunt::in_time(seconds, || {
        let mut found = Found::default();
        ask(&case, &mut found);
        found
    });
    Ok(say(&found, &known::list()?))
}

fn show(file: &Path) -> Result<bool, String> {
    use jas_dioxus::geometry::svg::document_to_svg;
    use jas_dioxus::geometry::test_json::document_to_test_json;
    let case = known::read_case(file)?;
    let doc = drawing::build(&case["drawing"]).ok_or("the case has no drawing that can be read")?;
    deed::restart_ids();
    println!("BEFORE\n{}\n{}", document_to_test_json(&doc), document_to_svg(&doc));
    let mut run = run::Run::new(doc, case["app"] == true);
    for step in case["steps"].as_array().into_iter().flatten() {
        run.step(step, &mut Found::default());
        let doc = run.document();
        println!("AFTER {step}\n{}\nselected: {:?}", document_to_test_json(&doc), doc.selection);
    }
    println!("THE FILE\n{}", document_to_svg(&run.document()));
    Ok(true)
}

fn small(file: &Path) -> Result<bool, String> {
    let write = |case: &Value| {
        std::fs::write(file, serde_json::to_string_pretty(case).unwrap() + "\n").map_err(|e| e.to_string())
    };
    let case = known::read_case(file)?;
    if let Some((end, small)) = hunt::small_if_deadly(file, &case) {
        println!("no crash: {end}");
        return write(&small).map(|_| true);
    }
    let entries = known::list()?;
    let new_ones = |case: &Value| {
        let mut found = Found::default();
        ask(case, &mut found);
        found.breaks.into_iter().filter(|b| !entries.iter().any(|e| e.covers(b))).collect::<Vec<_>>()
    };
    let Some(b) = new_ones(&case).into_iter().next() else {
        println!("nothing new breaks here");
        return Ok(true);
    };
    println!("{}: {}", b.law, b.what);
    write(&shrink::shrink(&case, 20_000, |c| new_ones(c).iter().any(|x| x.law == b.law && x.what == b.what)))?;
    Ok(true)
}
