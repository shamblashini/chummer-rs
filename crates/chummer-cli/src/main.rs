//! chummer-cli: inspect, check and convert `.chumrs` / `.chum5` /
//! `.chum5lz` characters from a terminal.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use chummer_core::attributes;
use chummer_core::character::Character;
use chummer_core::command::{self, Command, Envelope, Session};
use chummer_core::data;
use chummer_core::engine::Engine;
use chummer_core::lang::Language;
use chummer_core::print;
use chummer_core::sections;

const USAGE: &str = "\
chummer-cli — Shadowrun 5e character tools (chummer-rs)

USAGE:
    Character files are chummer-rs's .chumrs, or Chummer5a's .chum5 or
    compressed .chum5lz. Reading tells them apart by content; writing
    uses the format the output file's extension names.

    chummer-cli info <file.chum5>          Show a character sheet summary
    chummer-cli skills <file.chum5>        List skills with dice pools
    chummer-cli items <file.chum5>         List gear, ware, weapons and more
    chummer-cli check <file|dir>...        Load and recompute; report problems
    chummer-cli search <text> [kind]       Search game data (kind e.g. Gear)
    chummer-cli kinds                      List searchable data kinds

    chummer-cli hash <file.chum5>          Print the character's state hash (BLAKE3)
    chummer-cli apply <file.chum5> <log.json> [-o <out.chum5>]
                                           Apply commands (a JSON array of
                                           envelopes or commands) and print
                                           what each did; without -o nothing
                                           is written
    chummer-cli commands                   Print an example of every command as JSON
    chummer-cli convert <in> <out>         Convert between .chumrs, .chum5 and .chum5lz
                                           (by the output's extension); a
                                           .chumrs's history and guide state
                                           carry over to a .chumrs

    chummer-cli export <file.chum5> <XML|JSON|stylesheet> -o <out>   Export a character
    chummer-cli campaign new <out.chummercampaign> <name>   Create a campaign
    chummer-cli campaign add <campaign> <file.chum5> [options]
                                           Add a character to a campaign
        --kind <Player|NPC|Enemy|Critter|Spirit|Drone>  (default Player)
        --link                 keep the character in its file (default:
                               copy it into the campaign)
        --copies <n>           add n numbered copies with new GUIDs
        --player <name>  --group <name>
    chummer-cli campaign list <campaign>   List members, encounters and the feed
    chummer-cli roster <dir>...            List characters in folders
    chummer-cli new <out.chum5> [options]  Create a character (Priority / Sum-to-Ten)
        --settings <name|id>   preset (default Standard)
        --metatype <name>      e.g. Human, Elf (default Human)
        --metavariant <name>
        --priorities <HTASR>   letters for Heritage, Talent, Attributes,
                               Skills, Resources (default DEABC)
        --talent <value>       e.g. Mundane, Magician, Adept (default Mundane)
        --skills <a,b>         free talent skills
        --name <text>

    chummer-cli sheet <file.chum5> [options]  Print a character sheet to HTML
        -o <out.html>          output file (default: next to the character)
        --sheet <name>         sheet name or file (default: Shadowrun 5
                               (Skills grouped by Rating greater 0))
        --lang <code>          print language, e.g. de-de (default en-us)
        --notes                include item and skill notes
        --expenses             include the karma and nuyen log
        --xml <out.xml>        also write the print XML
        --all-sheets <dir>     render every sheet of the language into
                               <dir>/<sheet>.html; fails if any sheet does
        --pdf                  convert to PDF (needs chromium, wkhtmltopdf
                               or weasyprint; else print the HTML from a browser)
    chummer-cli sheets [lang]              List available sheets (bundled and your own)
    chummer-cli folders                    Show where your files live

    chummer-cli knowledge import [--books A,B] [--library <sourcebooks.xml>]
                                           Import item entries from your linked
                                           sourcebook PDFs (needs Poppler); they
                                           stay on this computer
    chummer-cli knowledge search <text>    Search the knowledge base
    chummer-cli knowledge extract <list.tsv> <out-dir> [--library <file>]
                                           Cut out the entries of the records in
                                           the list (data file, tab, record id per
                                           line) into one text file each, for
                                           checking the import by hand

    chummer-cli settings list              List settings presets (house rules)
    chummer-cli settings export <name|key> -o <file.xml>
                                           Save a preset as a Chummer settings file
    chummer-cli settings import <file.xml> [--overwrite | --keep-both]
                                           Install a shared settings file

    chummer-cli sources list               Show linked sourcebook PDFs
    chummer-cli sources import-wine [pfx]  Import PDF links from Chummer5a under Wine
    chummer-cli sources scan <dir>         Link PDFs in a folder by title
    chummer-cli sources detect             Find page offsets with pdftotext
    chummer-cli sources open <BOOK> <page> Open a book at a page, e.g. SR5 143
    chummer-cli sources viewer [template]  Show or set the PDF viewer command
";

fn main() -> ExitCode {
    // Exit quietly when piped into `head` and the like.
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    // `std::env::args` panics on an argument that is not UTF-8.
    let args: Result<Vec<String>, _> = std::env::args_os().skip(1).map(|a| a.into_string()).collect();
    let args = match args {
        Ok(a) => a,
        Err(bad) => {
            eprintln!("error: argument {:?} is not valid UTF-8", bad);
            return ExitCode::FAILURE;
        }
    };
    // Files from older versions' folders move once (macOS, Windows).
    chummer_core::paths::migrate_now();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<()> {
    let Some(cmd) = args.first() else {
        print!("{USAGE}");
        return Ok(());
    };
    let rest = &args[1..];
    match cmd.as_str() {
        "info" => info(&Engine::load()?, one_file(rest)?),
        "skills" => skills(&Engine::load()?, one_file(rest)?),
        "items" => items(one_file(rest)?),
        "check" => check(&Engine::load()?, rest),
        "search" => search(&Engine::load()?, rest),
        "sources" => sources_cmd(&Engine::load()?, rest),
        "knowledge" => knowledge_cmd(rest),
        "settings" => settings_cmd(&Engine::load()?, rest),
        "new" => new_cmd(&Engine::load()?, rest),
        "export" => export_cmd(&Engine::load()?, rest),
        "campaign" => campaign_cmd(rest),
        "convert" => convert_cmd(rest),
        "hash" => {
            let ch = load(one_file(rest)?)?;
            println!("{}", command::hex(&command::state_hash(&ch)));
            Ok(())
        }
        "apply" => apply_cmd(&Engine::load()?, rest),
        "commands" => {
            for c in Command::examples() {
                println!("{}", serde_json_line(&c));
            }
            Ok(())
        }
        "roster" => {
            let dirs: Vec<PathBuf> = rest.iter().map(PathBuf::from).collect();
            for e in chummer_core::roster::scan(&dirs) {
                let state = if e.career { "career" } else { "creation" };
                match &e.error {
                    Some(err) => println!("{:<28} ERROR {err}  {}", e.display_name(), e.path.display()),
                    None => println!("{:<28} {:<14} {:<9} karma {:<5} {}", e.display_name(), e.metatype, state, e.karma, e.path.display()),
                }
            }
            Ok(())
        }
        "sheet" => sheet_cmd(&Engine::load()?, rest),
        "sheets" => {
            for (name, path) in print::available_sheets(rest.first().map_or("en-us", String::as_str)) {
                println!("{name}\t{}", path.display());
            }
            Ok(())
        }
        "folders" => {
            let roots = chummer_core::paths::Roots::current().context("no home folder")?;
            println!("{:<20} {}", "User data", roots.data.display());
            if roots.config != roots.data {
                println!("{:<20} {}", "Configuration", roots.config.display());
            }
            for d in chummer_core::paths::UserDir::ALL {
                println!("{:<20} {}", d.label(), roots.dir(d).display());
            }
            Ok(())
        }
        "kinds" => {
            for (label, file, ..) in data::BROWSABLE {
                println!("{label:<20} {file}");
            }
            Ok(())
        }
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            Ok(())
        }
        other => bail!("unknown command {other:?}\n\n{USAGE}"),
    }
}

fn serde_json_line(c: &Command) -> String {
    let e = Envelope::new(c.clone(), 0, 0, "");
    let json = e.to_json();
    // Just the command part of the envelope.
    let start = json.find("\"cmd\":").map_or(0, |i| i + 6);
    let end = json.rfind(",\"seed\"").unwrap_or(json.len());
    json[start..end].to_owned()
}

/// `apply <file> <log.json> [-o <out>]`: run a command log through
/// `command::apply`, the same entry point the GUI uses.
fn apply_cmd(engine: &Engine, rest: &[String]) -> Result<()> {
    let (file, log, out) = match rest {
        [f, l] => (f, l, None),
        [f, l, o, out] if o == "-o" => (f, l, Some(out)),
        _ => bail!("usage: chummer-cli apply <file.chum5> <log.json> [-o <out.chum5>]"),
    };
    let mut session = Session::new(load(Path::new(file))?);
    let json = std::fs::read_to_string(log).with_context(|| format!("reading {log}"))?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let envelopes = command::parse_log(&json, now).with_context(|| format!("{log} is not a command log"))?;
    for (i, env) in envelopes.into_iter().enumerate() {
        match session.apply_envelope(engine, env) {
            Ok(r) if r.changed => println!("{:>3}  {}", i + 1, r.description),
            Ok(_) => println!("{:>3}  (no change)", i + 1),
            Err(e) => bail!("command {} rejected: {e}", i + 1),
        }
    }
    println!("version {}  hash {}", session.version(), command::hex(&session.state_hash()));
    if let Some(out) = out {
        session.save(engine, Path::new(out)).with_context(|| format!("writing {out}"))?;
        println!("wrote {out}");
        if !chummer_core::chumrs::is_chumrs(Path::new(out)) {
            eprintln!("note: {}", chummer_core::chumrs::CHUMMER_EXPORT_NOTICE);
        }
    }
    Ok(())
}

/// `campaign new|add|list`: local campaign files (the GM screen's).
fn campaign_cmd(rest: &[String]) -> Result<()> {
    use chummer_core::campaign::{Campaign, Member, MemberKind};
    let opt = |name: &str| rest.iter().position(|a| a == name).and_then(|i| rest.get(i + 1)).cloned();
    match rest {
        [c, out, name, ..] if c == "new" => {
            let mut camp = Campaign::new(name.as_str());
            camp.encounters.push(chummer_core::campaign::Encounter::new("Encounter 1"));
            camp.save(Path::new(out))?;
            println!("wrote {out} (campaign {})", camp.id);
            Ok(())
        }
        [c, file, ch_file, ..] if c == "add" => {
            let path = Path::new(file);
            let mut camp = Campaign::load(path)?;
            let ch_path = Path::new(ch_file);
            let ch = load(ch_path)?;
            let kind = MemberKind::from(opt("--kind").unwrap_or_else(|| "Character".into()));
            let mut m = if rest.iter().any(|a| a == "--link") {
                let abs = std::fs::canonicalize(ch_path).unwrap_or_else(|_| ch_path.to_owned());
                Member::linked(kind, &abs, &ch)
            } else {
                Member::embedded(kind, &ch)
            };
            m.player = opt("--player").unwrap_or_default();
            m.group = opt("--group").unwrap_or_default();
            match opt("--copies").map(|n| n.parse::<u32>()).transpose().context("--copies takes a number")? {
                Some(n) => {
                    let engine = Engine::load()?;
                    for id in camp.add_copies(&engine, &m, &ch, n) {
                        println!("added {} ({id})", camp.member(id).map(|m| m.name.as_str()).unwrap_or(""));
                    }
                }
                None => {
                    let id = camp.add(m);
                    println!("added {} ({id})", ch.display_name());
                }
            }
            camp.save(path)?;
            Ok(())
        }
        [c, file] if c == "list" => {
            let path = Path::new(file);
            let camp = Campaign::load(path)?;
            println!("{} ({}), created {}", camp.name, camp.id, camp.created);
            for (group, members) in camp.roster() {
                use chummer_core::campaign::RosterGroup;
                println!("{}:", match &group {
                    RosterGroup::Players => "Players",
                    RosterGroup::Named(g) => g,
                    RosterGroup::Others => "Other characters",
                });
                for m in members {
                    let hash = m.load_character(path.parent()).map_or_else(|e| format!("ERROR {e}"), |ch| command::hex(&command::state_hash(&ch))[..16].to_owned());
                    let place = if m.is_linked() { "linked" } else { "embedded" };
                    println!("  {:<28} {:<10} {:<12} {place:<8} {hash}  {}", m.name, m.player, m.group, m.id);
                }
            }
            for e in &camp.encounters {
                println!("encounter {:?}: {} combatants, round {}", e.name, e.combatants.len(), e.round);
            }
            for item in camp.log.iter().rev().take(20) {
                println!("  {} {}", chummer_core::chargen::iso_from_unix(item.at.div_euclid(1000)), item.description);
            }
            Ok(())
        }
        _ => bail!("usage: chummer-cli campaign new <out> <name> | add <campaign> <file> [--kind K] [--link] [--copies N] [--player P] [--group G] | list <campaign>"),
    }
}

/// `convert <in> <out>`: a character in another format. The export
/// totals Chummer reads (essence, attribute totals) are recomputed when the
/// game data is there.
fn convert_cmd(rest: &[String]) -> Result<()> {
    let [input, output] = rest else { bail!("usage: chummer-cli convert <in.chumrs|in.chum5|in.chum5lz> <out.chumrs|out.chum5|out.chum5lz>") };
    let (input, output) = (Path::new(input), Path::new(output));
    if !chummer_core::chum5lz::is_character_file(output) {
        bail!("{}: the output must end in .chumrs, .chum5 or .chum5lz", output.display());
    }
    let (mut ch, extras) = chummer_core::chumrs::load_any(input).with_context(|| format!("loading {}", input.display()))?;
    match Engine::load() {
        Ok(engine) => engine.save_with(&mut ch, output, &extras),
        Err(_) => ch.save_with(output, &extras),
    }
    .with_context(|| format!("writing {}", output.display()))?;
    println!("{} -> {}", input.display(), output.display());
    if !chummer_core::chumrs::is_chumrs(output) {
        eprintln!("note: {}", chummer_core::chumrs::CHUMMER_EXPORT_NOTICE);
    }
    Ok(())
}

fn one_file(rest: &[String]) -> Result<&Path> {
    match rest {
        [f] => Ok(Path::new(f)),
        _ => bail!("expected one .chumrs, .chum5 or .chum5lz file"),
    }
}

fn load(path: &Path) -> Result<Character> {
    Character::load(path).with_context(|| format!("loading {}", path.display()))
}

fn info(engine: &Engine, path: &Path) -> Result<()> {
    let ch = load(path)?;
    let s = engine.sheet(&ch);
    println!("{}", ch.display_name());
    let meta = [ch.field("metatype"), ch.field("metavariant"), ch.field("sex"), ch.field("age")];
    println!("{}", meta.iter().filter(|m| !m.is_empty()).cloned().collect::<Vec<_>>().join(" · "));
    println!(
        "{} · {} · settings: {}",
        if ch.created { "Career mode" } else { "Creation mode" },
        ch.field("buildmethod"),
        engine.settings().resolve_for(&ch).map(|p| p.name()).unwrap_or_default()
    );
    if let Some(missing) = engine.settings().missing_preset(&ch.field("settings")) {
        let fallback = engine.settings().fallback().map(|p| p.name()).unwrap_or_default();
        println!("warning: settings file {missing:?} is not installed; costs and budgets use {fallback}");
    }
    println!();
    for group in [attributes::PHYSICAL, attributes::MENTAL, attributes::SPECIAL] {
        for name in group {
            if !attributes::shown(&ch, name, engine.rules_for(&ch).mys_adept_second_mag_attribute) {
                continue;
            }
            if let Some(a) = s.attr_values(name) {
                let aug = if a.total != a.value { format!(" ({})", a.total) } else { String::new() };
                println!("  {:<14} {:>2}{:<5} max {}/{}", attributes::long_name(name), a.value, aug, a.total_max, a.total_aug_max);
            }
        }
        println!();
    }
    println!("  Essence           {:.2}", s.essence);
    println!("  Initiative        {} + {}d6", s.initiative, s.initiative_dice);
    println!("  Astral init.      {} + {}d6", s.astral_initiative, s.astral_initiative_dice);
    println!("  Matrix (cold/hot) {} + {}d6 / {} + {}d6", s.matrix_cold_initiative, s.matrix_cold_dice, s.matrix_hot_initiative, s.matrix_hot_dice);
    println!("  Condition monitor physical {} (filled {}), stun {} (filled {}), overflow {}", s.physical_cm, ch.physical_cm_filled, s.stun_cm, ch.stun_cm_filled, s.cm_overflow);
    println!("  Limits            physical {}, mental {}, social {}, astral {}", s.limit_physical, s.limit_mental, s.limit_social, s.limit_astral);
    println!("  Composure {}, Judge Intentions {}, Memory {}, Lift/Carry {}", s.composure, s.judge_intentions, s.memory, s.lift_carry);
    println!("  Armor             {}", s.armor);
    println!("  Karma {} · Nuyen {}", ch.karma, chummer_core::format::nuyen(ch.nuyen));
    Ok(())
}

fn skills(engine: &Engine, path: &Path) -> Result<()> {
    let ch = load(path)?;
    let s = engine.sheet(&ch);
    println!("{:<34} {:<4} {:>6} {:>5}  specializations", "Active skill", "attr", "rating", "pool");
    for sk in s.skills.iter().filter(|k| k.rating > 0) {
        let spec = if sk.specs.is_empty() { String::new() } else { format!("{} (+{})", sk.specs.join(", "), sk.spec_bonus) };
        println!("{:<34} {:<4} {:>6} {:>5}  {spec}", sk.name, sk.attribute, sk.rating, sk.pool);
    }
    println!();
    println!("{:<34} {:<12} {:>6} {:>5}", "Knowledge skill", "type", "rating", "pool");
    for k in &s.knowledge_skills {
        let pool = if k.native { "N".into() } else { k.pool.to_string() };
        println!("{:<34} {:<12} {:>6} {:>5}", k.name, k.category, if k.native { "N".into() } else { k.rating.to_string() }, pool);
    }
    Ok(())
}

fn items(path: &Path) -> Result<()> {
    let ch = load(path)?;
    let all = [sections::QUALITIES, sections::CONTACTS]
        .iter()
        .chain(sections::MAGIC)
        .chain(sections::EQUIPMENT)
        .copied()
        .collect::<Vec<_>>();
    for sec in all {
        let list = ch.items(sec.container, sec.item);
        if list.is_empty() {
            continue;
        }
        println!("{} ({})", sec.label, list.len());
        for it in list {
            print_item(&sec, it, 1);
        }
        println!();
    }
    Ok(())
}

fn print_item(sec: &sections::Section, e: &chummer_core::xml::Element, depth: usize) {
    let extra: Vec<String> = sec.columns[1..]
        .iter()
        .filter_map(|c| {
            let v = e.get(c.field);
            (!v.is_empty() && v != "0").then(|| format!("{} {v}", c.header))
        })
        .collect();
    println!("{}{}  {}", "  ".repeat(depth), e.get("name"), extra.join(" · "));
    for (container, item) in sec.child_containers {
        if let Some(c) = e.child(container) {
            for child in c.children_named(item) {
                print_item(sec, child, depth + 1);
            }
        }
    }
}

fn check(engine: &Engine, targets: &[String]) -> Result<()> {
    let mut files: Vec<PathBuf> = Vec::new();
    for t in targets {
        let p = PathBuf::from(t);
        if p.is_dir() {
            for e in std::fs::read_dir(&p)? {
                let f = e?.path();
                if chummer_core::chum5lz::is_character_file(&f) {
                    files.push(f);
                }
            }
        } else {
            files.push(p);
        }
    }
    if files.is_empty() {
        bail!("no .chumrs, .chum5 or .chum5lz files given");
    }
    files.sort();
    let mut problems = 0;
    for f in &files {
        match Character::load(f) {
            Ok(ch) => {
                let s = engine.sheet(&ch);
                let diffs: Vec<String> = ch
                    .attributes
                    .iter()
                    .filter(|a| a.name != "ESS" && a.category != "Shapeshifter")
                    .filter_map(|a| {
                        let saved = a.saved_total?;
                        let got = s.attr(&a.name);
                        (got != saved).then(|| format!("{} {got} (file says {saved})", a.name))
                    })
                    .collect();
                if diffs.is_empty() {
                    println!("ok    {}", f.display());
                } else {
                    problems += 1;
                    println!("DIFF  {}: {}", f.display(), diffs.join(", "));
                }
            }
            Err(e) => {
                problems += 1;
                println!("FAIL  {e}");
            }
        }
    }
    println!("{} files, {problems} with problems", files.len());
    Ok(())
}

fn search(engine: &Engine, rest: &[String]) -> Result<()> {
    let Some(text) = rest.first() else { bail!("expected search text") };
    let kind = rest.get(1).map(|k| k.to_lowercase());
    let needle = text.to_lowercase();
    for (label, file, container, item) in data::BROWSABLE {
        if kind.as_ref().is_some_and(|k| !label.to_lowercase().contains(k.as_str())) {
            continue;
        }
        let doc = engine.store.doc(file)?;
        for r in data::records(&doc, container, item) {
            if r.name().to_lowercase().contains(&needle) {
                println!("{:<18} {:<45} {:<28} {} p.{}", label, r.name(), r.category(), r.source(), r.page());
            }
        }
    }
    Ok(())
}

fn settings_cmd(engine: &Engine, rest: &[String]) -> Result<()> {
    use chummer_core::settings::{self, ImportMode};
    let lib = engine.settings();
    match rest.first().map(String::as_str) {
        None | Some("list") => {
            for p in &lib.presets {
                let kind = if p.file.is_some() { "yours" } else { "built-in" };
                println!("{:<40} {:<9} {:<11} {}", p.name(), kind, p.build_method(), p.key());
            }
            if let Some(d) = settings::user_settings_dir() {
                println!("user settings: {}", d.display());
            }
        }
        Some("export") => {
            let name = rest.get(1).filter(|a| *a != "-o").context("expected a preset name or key")?;
            let preset = lib.find(name).with_context(|| format!("no settings preset {name:?} (see `settings list`)"))?;
            let out = rest.iter().position(|a| a == "-o").and_then(|i| rest.get(i + 1)).context("missing -o OUT")?;
            settings::export(preset, Path::new(out)).with_context(|| format!("writing {out}"))?;
            println!("{} -> {out}", preset.name());
        }
        Some("import") => {
            let file = rest.get(1).context("expected a settings file")?;
            let mode = match (rest.iter().any(|a| a == "--overwrite"), rest.iter().any(|a| a == "--keep-both")) {
                (true, true) => bail!("--overwrite and --keep-both exclude each other"),
                (true, false) => ImportMode::Overwrite,
                (false, true) => ImportMode::KeepBoth,
                _ => ImportMode::New,
            };
            let dir = settings::user_settings_dir().context("no settings directory")?;
            let plan = lib.plan_import(Path::new(file), &dir).map_err(anyhow::Error::msg)?;
            let done = settings::import(&plan, &lib, &dir, &mode).map_err(|e| anyhow::anyhow!("{e}; pass --overwrite or --keep-both"))?;
            println!("{} installed as {} (characters refer to it as {})", done.name, done.path.display(), done.key);
        }
        Some(other) => bail!("unknown settings command {other:?}"),
    }
    Ok(())
}

fn sources_cmd(engine: &Engine, rest: &[String]) -> Result<()> {
    use chummer_core::sources::{self, SourceRef, SourcebookLibrary};
    let mut lib = SourcebookLibrary::load();
    let books = sources::book_list(&engine.store);
    let name_of = |code: &str| books.iter().find(|b| b.code == code).map(|b| b.name.clone()).unwrap_or_default();
    match rest.first().map(String::as_str) {
        None | Some("list") => {
            println!("viewer: {}", if lib.viewer.is_empty() { "(none)" } else { &lib.viewer });
            for b in &books {
                let link = lib.books.get(&b.code).cloned().unwrap_or_default();
                match &link.path {
                    Some(p) => {
                        let warn = if p.is_file() { "" } else { "  [missing]" };
                        println!("{:<8} {:<45} {:+} {}{warn}", b.code, b.name, link.offset, p.display());
                    }
                    None => println!("{:<8} {:<45}    -", b.code, b.name),
                }
            }
            println!("{} of {} books linked", lib.linked_count(), books.len());
        }
        Some("import-wine") => {
            let prefixes: Vec<PathBuf> = match rest.get(1) {
                Some(p) => vec![PathBuf::from(p)],
                None => sources::find_wine_prefixes(),
            };
            if prefixes.is_empty() {
                bail!("no Wine prefix with Chummer5a sourcebook settings found; pass one explicitly");
            }
            for pfx in prefixes {
                let found = sources::import_from_wine(&pfx)?;
                println!("{}: {} linked books", pfx.display(), found.len());
                for (code, path, offset) in found {
                    let ok = if path.is_file() { "" } else { "  [file missing]" };
                    println!("  {code:<8} {offset:+} {}{ok}", path.display());
                    lib.books.insert(code, sources::Sourcebook { path: Some(path), offset });
                }
            }
            lib.save()?;
        }
        Some("scan") => {
            let Some(dir) = rest.get(1) else { bail!("expected a folder") };
            let res = sources::scan(Path::new(dir), &books, sources::pdf_pages);
            for f in &res.found {
                let how = if f.by_text { " (by text)" } else { "" };
                println!("  {:<8} {:<40} {}{how}", f.code, name_of(&f.code), f.path.display());
                let e = lib.books.entry(f.code.clone()).or_default();
                e.path = Some(f.path.clone());
                if let Some(off) = f.offset {
                    e.offset = off;
                }
            }
            println!("{} books matched", res.found.len());
            if !res.unmatched.is_empty() {
                println!("Not linked:");
                for (path, why) in &res.unmatched {
                    let why = match why {
                        sources::Unmatched::OtherEdition => "another edition".to_owned(),
                        sources::Unmatched::Errata => "errata or FAQ with no book of its own".to_owned(),
                        sources::Unmatched::Duplicate(c) => format!("another file is already linked to {c}"),
                        sources::Unmatched::NoBook => "no book in Chummer's data".to_owned(),
                    };
                    println!("  {}  ({why})", path.file_name().unwrap_or_default().to_string_lossy());
                }
            }
            lib.save()?;
        }
        Some("detect") => {
            if sources::which("pdftotext").is_none() {
                bail!("pdftotext not found; install poppler");
            }
            for b in &books {
                let Some(link) = lib.books.get(&b.code).cloned() else { continue };
                let Some(path) = link.path.filter(|p| p.is_file()) else { continue };
                match sources::detect_offset(&path, b) {
                    Some(off) => {
                        let note = if off != link.offset { format!("  (was {:+})", link.offset) } else { String::new() };
                        println!("  {:<8} {off:+}{note}", b.code);
                        lib.books.get_mut(&b.code).unwrap().offset = off;
                    }
                    None => println!("  {:<8} not found, keeping {:+}", b.code, link.offset),
                }
            }
            lib.save()?;
        }
        Some("open") => {
            let (Some(book), Some(page)) = (rest.get(1), rest.get(2)) else { bail!("expected BOOK PAGE") };
            let r = SourceRef::new(book, page).context("invalid page")?;
            println!("{}", lib.command_for(&r)?.join(" "));
            lib.open(&r)?;
        }
        Some("viewer") => match rest.get(1) {
            Some(t) => {
                lib.viewer = rest[1..].join(" ");
                lib.save()?;
                println!("viewer set to: {}", lib.viewer);
                let _ = t;
            }
            None => {
                println!("current: {}", lib.viewer);
                for v in sources::installed_viewers() {
                    println!("installed: {:<32} {}", v.name, v.template);
                }
            }
        },
        Some(other) => bail!("unknown sources command {other:?}"),
    }
    Ok(())
}

fn new_cmd(engine: &Engine, rest: &[String]) -> Result<()> {
    use chummer_core::chargen::{self, NewCharacter, Priorities};
    let Some(out) = rest.first() else { bail!("expected an output file") };
    let opt = |k: &str, default: &str| -> String {
        rest.iter().position(|a| a == k).and_then(|i| rest.get(i + 1)).cloned().unwrap_or_else(|| default.to_owned())
    };
    let settings = opt("--settings", "Standard");
    let lib = engine.settings();
    let preset = lib.presets.iter().find(|p| p.name() == settings || p.id() == settings).context("unknown settings preset")?;
    let letters: Vec<char> = opt("--priorities", "DEABC").to_uppercase().chars().collect();
    if letters.len() != 5 {
        bail!("--priorities needs five letters");
    }
    let spec = NewCharacter {
        settings_id: preset.id(),
        metatype: opt("--metatype", "Human"),
        metavariant: Some(opt("--metavariant", "")).filter(|v| !v.is_empty()),
        priorities: Priorities([letters[0], letters[1], letters[2], letters[3], letters[4]]),
        talent: opt("--talent", "Mundane"),
        talent_skills: opt("--skills", "").split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect(),
        name: opt("--name", "New Runner"),
    };
    let mut ch = chargen::create(engine, &spec).map_err(anyhow::Error::msg)?;
    engine.save(&mut ch, Path::new(out))?;
    println!("wrote {out}");
    Ok(())
}

/// `sheet`: render a character with an XSLT sheet (Chummer's
/// CharacterSheetViewer, as a command).
fn sheet_cmd(engine: &Engine, rest: &[String]) -> Result<()> {
    let Some(file) = rest.first() else { bail!("expected a .chumrs, .chum5 or .chum5lz file") };
    let opt = |k: &str| rest.iter().position(|a| a == k).and_then(|i| rest.get(i + 1)).cloned();
    let flag = |k: &str| rest.iter().any(|a| a == k);
    let lang_code = opt("--lang").unwrap_or_else(|| "en-us".into());
    let ch = load(Path::new(file))?;
    let lang_dir = data::resource_dir("lang").context("lang directory not found")?;
    let lang = Language::load(&lang_dir, &lang_code);
    let opts = print::PrintOptions { notes: flag("--notes"), expenses: flag("--expenses"), ..Default::default() };
    let xml = print::print_xml_with(&ch, engine, &lang, opts);
    if let Some(x) = opt("--xml") {
        std::fs::write(&x, xml.to_xml_string()).with_context(|| format!("writing {x}"))?;
    }
    if let Some(dir) = opt("--all-sheets") {
        return all_sheets(&xml, &lang_code, Path::new(&dir));
    }
    let sheet_name = opt("--sheet").unwrap_or_else(|| print::DEFAULT_SHEET.into());
    let xsl = print::find_sheet(&lang_code, &sheet_name)
        .with_context(|| format!("no sheet {sheet_name:?} for {lang_code}; see `chummer-cli sheets {lang_code}`"))?;
    let out = opt("-o").map(PathBuf::from).unwrap_or_else(|| Path::new(file).with_extension("html"));
    let report = print::render_report(&xml, &xsl, &out)?;
    if !report.warnings.trim().is_empty() {
        eprintln!("{}", report.warnings.trim_end());
    }
    println!("wrote {}", out.display());
    if flag("--pdf") {
        let pdf = out.with_extension("pdf");
        print::html_to_pdf(&out, &pdf)?;
        println!("wrote {}", pdf.display());
    }
    Ok(())
}

fn export_cmd(engine: &Engine, rest: &[String]) -> Result<()> {
    let (Some(file), Some(format)) = (rest.first(), rest.get(1)) else {
        let names: Vec<String> = chummer_core::export::BUILT_IN.iter().map(|s| s.to_string()).chain(chummer_core::export::stylesheets().into_iter().map(|(n, _)| n)).collect();
        bail!("expected FILE FORMAT -o OUT; formats: {}", names.join(", "));
    };
    let out = rest.iter().position(|a| a == "-o").and_then(|i| rest.get(i + 1)).context("missing -o OUT")?;
    let ch = load(Path::new(file))?;
    let lang = chummer_core::lang::Language::load(&data::resource_dir("lang").context("lang dir")?, "en-us");
    chummer_core::export::export(&ch, engine, &lang, format, Path::new(out))?;
    println!("wrote {out}");
    Ok(())
}

/// `sheet --all-sheets <dir>`: render the print XML with every sheet of
/// the language, report each, and fail if any sheet errors or warns.
fn all_sheets(xml: &chummer_core::xml::Element, lang_code: &str, dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let sheets = print::available_sheets(lang_code);
    if sheets.is_empty() {
        bail!("no sheets for {lang_code}");
    }
    let mut failed = 0;
    for (name, xsl) in &sheets {
        // Characters Windows does not allow in file names ("Rating > 0").
        let file_name: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*') { '_' } else { c }).collect();
        let out = dir.join(format!("{file_name}.html"));
        match print::render_report(xml, xsl, &out) {
            Ok(r) if r.warnings.trim().is_empty() => println!("OK    {name}"),
            Ok(r) => {
                failed += 1;
                println!("WARN  {name}: {}", r.warnings.trim().replace('\n', " | "));
            }
            Err(e) => {
                failed += 1;
                println!("FAIL  {name}: {e}");
            }
        }
    }
    println!("{} of {} sheets rendered into {}", sheets.len() - failed, sheets.len(), dir.display());
    if failed > 0 {
        bail!("{failed} sheet(s) failed");
    }
    Ok(())
}

fn knowledge_cmd(rest: &[String]) -> Result<()> {
    use chummer_core::knowledge::{self, import, Store};
    use chummer_core::sources::SourcebookLibrary;
    let opt = |name: &str| rest.iter().position(|a| a == name).and_then(|i| rest.get(i + 1)).cloned();
    let lib = match opt("--library") {
        Some(p) => SourcebookLibrary::from_xml(&chummer_core::xml::parse(&std::fs::read_to_string(&p)?)?),
        None => SourcebookLibrary::load(),
    };
    let db = || -> Result<Store> {
        let path = opt("--db").map(PathBuf::from).or_else(knowledge::default_path).context("no data folder")?;
        Ok(Store::open(&path)?)
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    match rest.first().map(String::as_str) {
        Some("import") => {
            import::available()?;
            let engine = Engine::load()?;
            let books: Vec<String> = opt("--books").map(|b| b.split(',').map(str::to_owned).collect()).unwrap_or_default();
            let targets: Vec<import::Target> = import::targets(&engine.store).into_iter().filter(|t| books.is_empty() || books.contains(&t.source.book)).filter(|t| lib.is_linked(&t.source.book)).collect();
            let results = import::run(&lib, &targets, |d, n| eprint!("\r{d}/{n}"), &cancel);
            eprintln!();
            let entries: Vec<knowledge::Entry> = results.iter().filter_map(|(_, r)| if let import::Got::Found(e, _) = r { Some(e.clone()) } else { None }).collect();
            let mut own = db()?;
            let n = own.import(&entries)?;
            own.set_reader()?;
            let missing = results.iter().filter(|(_, r)| *r == import::Got::NotFound).count();
            let unsure = results.iter().filter(|(_, r)| *r == import::Got::Ambiguous).count();
            println!("{} found ({} new, {} read better than before), {missing} not found, {unsure} ambiguous", entries.len(), n.added, n.refreshed);
        }
        Some("search") => {
            // The words, not the options or their values.
            let mut words = Vec::new();
            let mut it = rest[1..].iter();
            while let Some(a) = it.next() {
                if a.starts_with("--") {
                    it.next();
                } else {
                    words.push(a.clone());
                }
            }
            let text = words.join(" ");
            for h in db()?.search(&text, 20) {
                println!("{} ({} p. {})  {}", h.title, h.book, h.page, h.snippet);
            }
        }
        Some("extract") => {
            import::available()?;
            let (Some(list), Some(out)) = (rest.get(1), rest.get(2)) else { bail!("usage: knowledge extract <list.tsv> <out-dir>") };
            let engine = Engine::load()?;
            let all = import::targets(&engine.store);
            // "all": every record with a linked book.
            let wanted: Vec<import::Target> = if list == "all" {
                all.into_iter().filter(|t| lib.is_linked(&t.source.book)).collect()
            } else {
                std::fs::read_to_string(list)?
                    .lines()
                    .filter_map(|l| {
                        let mut it = l.split('\t');
                        let (file, id) = (it.next()?.trim(), it.next()?.trim());
                        all.iter().find(|t| t.file == file && t.record.eq_ignore_ascii_case(id)).cloned()
                    })
                    .collect()
            };
            std::fs::create_dir_all(out)?;
            let results = import::run(&lib, &wanted, |_, _| {}, &cancel);
            let mut summary = String::new();
            let mut jumps = String::new();
            for (t, r) in &results {
                let verdict = match r {
                    import::Got::Found(e, j) => {
                        for (a, b) in j {
                            jumps.push_str(&format!("{}\t{}\t{a}\t{b}\n", t.source, t.name));
                        }
                        let name: String = t.name.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
                        std::fs::write(Path::new(out).join(format!("{}-{}-{name}.txt", t.source.book, t.source.page)), e.original.clone().unwrap_or_default())?;
                        "found"
                    }
                    import::Got::NotFound => "NOT FOUND",
                    import::Got::Ambiguous => "AMBIGUOUS",
                    import::Got::NoBook => "NO BOOK",
                };
                summary.push_str(&format!("{verdict}\t{}\t{}\t{}\t{}\n", t.file, t.record, t.source, t.name));
            }
            std::fs::write(Path::new(out).join("summary.tsv"), &summary)?;
            std::fs::write(Path::new(out).join("jumps.tsv"), &jumps)?;
            print!("{summary}");
        }
        Some("books-index") => {
            // The full-text index of the library's PDFs (--db: where).
            let path = opt("--db").map(PathBuf::from).or_else(knowledge::books::default_path).context("no data folder")?;
            let mut ix = knowledge::books::BooksIndex::open(&path)?;
            let t = std::time::Instant::now();
            let n = ix.update(&knowledge::books::pdfs(&lib), |d, n| eprint!("\r{d}/{n}"), &cancel)?;
            eprintln!();
            let size: u64 = ["", "-wal"].iter().filter_map(|x| std::fs::metadata(format!("{}{x}", path.display())).ok()).map(|m| m.len()).sum();
            println!("{} read, {} kept, {} dropped, {} failed; {} pages read; {} pages in all; {:.1} s; {:.1} MB", n.read, n.kept, n.dropped, n.failed, n.pages, ix.pages(), t.elapsed().as_secs_f64(), size as f64 / 1e6);
        }
        Some("pdfium-lines") => {
            // A page's lines as the import gets them through pdfium.
            let (book, page) = (rest.get(1).context("book")?, rest.get(2).and_then(|p| p.parse::<u32>().ok()).context("PDF page")?);
            let path = lib.books.get(book.as_str()).and_then(|b| b.path.clone()).context("not linked")?;
            for p in knowledge::pdfium::read_pages(&path, page, page).unwrap_or_default() {
                for l in &p.lines {
                    println!("{:>5} {:>5} {:>5} {:>3} {:<22} {}", l.top, l.left, l.width, l.font.size, l.font.family, l.text());
                }
            }
        }
        Some("pdfium-fonts") => {
            // The fonts of a page as pdfium reads them: name, weight, italic.
            let (book, page) = (rest.get(1).context("book")?, rest.get(2).and_then(|p| p.parse::<u32>().ok()).context("PDF page")?);
            let path = lib.books.get(book.as_str()).and_then(|b| b.path.clone()).context("not linked")?;
            let doc = knowledge::pdfium::Doc::open(&path).map_err(anyhow::Error::msg)?;
            if let Some(needle) = rest.get(3) {
                // The characters around a text: box, size, font.
                let gs = doc.glyphs(page);
                let text: String = gs.iter().map(|g| g.ch).collect();
                if let Some(i) = text.find(needle.as_str()).map(|b| text[..b].chars().count()) {
                    for g in &gs[i.saturating_sub(8)..(i + needle.chars().count() + 4).min(gs.len())] {
                        println!("{:?} l={:.1} t={:.1} r={:.1} b={:.1} base={:.2} size={:.2} {} gen={} poppler-zoomed-top={:.2}", g.ch, g.left, g.top, g.right, g.bottom, g.baseline, g.size, g.font, g.generated, g.top * 1.5);
                    }
                }
                return Ok(());
            }
            let mut seen: Vec<(String, bool, bool, String)> = Vec::new();
            for g in doc.glyphs(page) {
                let k = (g.font.clone(), g.bold, g.italic, format!("{:.1}", g.size));
                if !seen.contains(&k) {
                    println!("{} bold={} italic={} size={} first={:?}", k.0, k.1, k.2, k.3, g.ch);
                    seen.push(k);
                }
            }
        }
        Some("pdfium-bench") => {
            // Render timings: every linked book, a few pages each.
            let width: u32 = opt("--width").and_then(|v| v.parse().ok()).unwrap_or(1200);
            println!("pdfium: {}", knowledge::pdfium::library_path().map(|p| p.display().to_string()).unwrap_or_else(|| "system".into()));
            let (mut open_ms, mut render, mut glyphs, mut n) = (0.0, Vec::new(), Vec::new(), 0);
            for (code, b) in &lib.books {
                let Some(path) = &b.path else { continue };
                let t = std::time::Instant::now();
                let doc = match knowledge::pdfium::Doc::open(path) {
                    Ok(d) => d,
                    Err(e) => {
                        println!("{code}: {e}");
                        continue;
                    }
                };
                let outline = doc.outline().len();
                open_ms += t.elapsed().as_secs_f64() * 1000.0;
                let pages = doc.pages();
                for p in [1, pages / 3, pages / 2, pages * 2 / 3].into_iter().filter(|p| *p >= 1) {
                    let t = std::time::Instant::now();
                    let pic = doc.render(p, width).map_err(anyhow::Error::msg)?;
                    render.push(t.elapsed().as_secs_f64() * 1000.0);
                    let t = std::time::Instant::now();
                    let g = doc.glyphs(p);
                    glyphs.push(t.elapsed().as_secs_f64() * 1000.0);
                    if p == 1 && n < 3 {
                        println!("{code}: {pages} pages, {outline} bookmarks, page 1 {}x{} px, {} characters", pic.width, pic.height, g.len());
                    }
                }
                n += 1;
            }
            let stat = |v: &mut Vec<f64>| {
                v.sort_by(f64::total_cmp);
                (v.iter().sum::<f64>() / v.len().max(1) as f64, v.get(v.len() / 2).copied().unwrap_or(0.0), v.last().copied().unwrap_or(0.0))
            };
            let (r, g) = (stat(&mut render), stat(&mut glyphs));
            println!("{n} books; open + outline {:.1} ms a book; render at {width} px: mean {:.0} ms, median {:.0} ms, max {:.0} ms ({} pages); characters: mean {:.0} ms, median {:.0} ms, max {:.0} ms", open_ms / n.max(1) as f64, r.0, r.1, r.2, render.len(), g.0, g.1, g.2);
        }
        Some("books-search") => {
            let path = opt("--db").map(PathBuf::from).or_else(knowledge::books::default_path).context("no data folder")?;
            let ix = knowledge::books::BooksIndex::open(&path)?;
            let mut words = Vec::new();
            let mut it = rest[1..].iter();
            while let Some(a) = it.next() {
                if a.starts_with("--") {
                    it.next();
                } else {
                    words.push(a.clone());
                }
            }
            let t = std::time::Instant::now();
            let limit = opt("--limit").and_then(|v| v.parse().ok()).unwrap_or(20);
            let hits = ix.search(&words.join(" "), &[], limit);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            for h in hits.iter().take(20) {
                println!("{} p. {} (PDF {})  {}", h.book, h.printed, h.pdf_page, h.section);
            }
            println!("{} hits in {ms:.1} ms", hits.len());
        }
        Some("coverage") => {
            // How many records of the game data have a text, by kind:
            // their own entry, a family's (a variant), or none.
            let engine = Engine::load()?;
            let store = db()?;
            let mut rows: std::collections::BTreeMap<String, [usize; 5]> = Default::default();
            for t in import::targets(&engine.store) {
                let kind = if t.kind == knowledge::Kind::Rule {
                    "Rules and actions".to_owned()
                } else {
                    chummer_core::data::BROWSABLE.iter().find(|b| b.1 == t.file).map_or_else(|| format!("Other ({})", t.file.trim_end_matches(".xml")), |b| b.0.to_owned())
                };
                let r = rows.entry(kind).or_default();
                let linked = lib.is_linked(&t.source.book);
                r[0] += 1;
                r[1] += usize::from(linked);
                if store.contains(&knowledge::record_key(&t.file, &t.record)) {
                    r[2] += 1;
                } else if t.kind == knowledge::Kind::Item && store.related(&t.file, &t.name).is_some() {
                    r[3] += 1;
                } else if linked {
                    r[4] += 1;
                }
            }
            println!("kind\trecords\tPDF linked\town text\tfamily's text\tno text (PDF linked)");
            let mut total = [0usize; 5];
            for (k, r) in &rows {
                println!("{k}\t{}\t{}\t{}\t{}\t{}", r[0], r[1], r[2], r[3], r[4]);
                for i in 0..5 {
                    total[i] += r[i];
                }
            }
            println!("Total\t{}\t{}\t{}\t{}\t{}", total[0], total[1], total[2], total[3], total[4]);
        }
        Some("explain-rule") => {
            // Development: what the parser makes of a rule (pages around it).
            let (Some(book), Some(page), Some(name)) = (rest.get(1), rest.get(2).and_then(|p| p.parse::<i32>().ok()), rest.get(3)) else { bail!("usage: knowledge explain-rule <book> <page> <name>") };
            let b = lib.books.get(book.as_str()).and_then(|b| b.path.clone().map(|p| (p, b.offset))).context("book not linked")?;
            let p = (page + b.1) as u32;
            let pdf = chummer_core::knowledge::pdf::RULE_PAGES_BEFORE;
            let pages = import::read_pages(&b.0, p.saturating_sub(pdf), p + 2 + chummer_core::knowledge::pdf::RULE_LIST_PAGES).unwrap_or_default();
            let body = import::sample_fonts(&b.0, &import::spread(&[p])).body().context("no body font")?;
            let outline = import::read_outline(&b.0);
            let hints = chummer_core::knowledge::pdf::outline_pages(&outline, p, name);
            match chummer_core::knowledge::pdf::extract_rule(&pages, p, name, &body, &hints) {
                chummer_core::knowledge::pdf::Outcome::Found(f) => println!("found on PDF page {}: {} characters\n{}", f.page, f.text.chars().count(), f.text),
                o => println!("{o:?} (hints {hints:?})"),
            }
        }
        Some("explain") => {
            // Development: how the parser reads a PDF page.
            let (Some(book), Some(page), Some(name)) = (rest.get(1), rest.get(2).and_then(|p| p.parse::<i32>().ok()), rest.get(3)) else { bail!("usage: knowledge explain <book> <page> <name>") };
            let b = lib.books.get(book.as_str()).and_then(|b| b.path.clone().map(|p| (p, b.offset))).context("book not linked")?;
            let p = (page + b.1) as u32;
            let pages = import::read_pages(&b.0, p.saturating_sub(1), p + 1 + chummer_core::knowledge::pdf::PAGES_AFTER).unwrap_or_default();
            let body = import::sample_fonts(&b.0, &import::spread(&[p])).body();
            print!("{}", chummer_core::knowledge::pdf::explain(&pages, name, body.as_ref()));
        }
        _ => bail!("usage: knowledge import | search <text> | extract <list.tsv> <out-dir>"),
    }
    Ok(())
}
