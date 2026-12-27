//! A `[board]` command for a gaming PC: a gaming centre in the pill (games of Steam, Xbox, Epic and others by
//! when they were last played, friends, Discord), the graphics card and drives in the health island.
//! Prints JSON once and ends. Reads local files, the registry and `nvidia-smi`. Only with a Steam Web API key in
//! `%LOCALAPPDATA%\Smooth\steam-key.txt` does it use the network, to ask Steam which friends are online.
//! Build: `rustc --edition 2021 -O -C strip=symbols gaming-board.rs`
use std::ffi::c_void;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::time::{SystemTime, UNIX_EPOCH};

const NO_WINDOW: u32 = 0x0800_0000;
const GB: f64 = 1073741824.0;
const XBOX_APP: &str = "Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App";

#[link(name = "kernel32")]
extern "system" {
    fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, total: *mut u64, all: *mut u64) -> i32;
}
#[link(name = "advapi32")]
extern "system" {
    fn RegOpenKeyExW(key: isize, sub: *const u16, options: u32, access: u32, out: *mut isize) -> i32;
    fn RegEnumKeyExW(key: isize, i: u32, name: *mut u16, len: *mut u32, r: *mut u32, class: *mut u16, class_len: *mut u32, time: *mut u64) -> i32;
    fn RegGetValueW(key: isize, sub: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
    fn RegCloseKey(key: isize) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
/// A key below HKEY_CURRENT_USER.
struct Key(isize);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}
impl Key {
    fn open(path: &str) -> Option<Key> {
        let mut k = 0;
        (unsafe { RegOpenKeyExW(0x8000_0001u32 as i32 as isize, wide(path).as_ptr(), 0, 0x20019, &mut k) } == 0).then_some(Key(k))
    }
    fn children(&self) -> Vec<String> {
        let mut all = vec![];
        for i in 0.. {
            let (mut name, mut n) = ([0u16; 256], 256);
            if unsafe { RegEnumKeyExW(self.0, i, name.as_mut_ptr(), &mut n, null_mut(), null_mut(), null_mut(), null_mut()) } != 0 {
                break;
            }
            all.push(String::from_utf16_lossy(&name[..n as usize]));
        }
        all
    }
    fn text(&self, sub: &str, name: &str) -> Option<String> {
        let (mut b, mut n) = ([0u16; 1024], 2048);
        let r = unsafe { RegGetValueW(self.0, wide(sub).as_ptr(), wide(name).as_ptr(), 2, null_mut(), b.as_mut_ptr().cast(), &mut n) };
        (r == 0).then(|| String::from_utf16_lossy(&b[..n as usize / 2]).trim_end_matches('\0').to_string()).filter(|s| !s.is_empty())
    }
    /// A number of 32 or 64 bits.
    fn number(&self, sub: &str, name: &str) -> Option<u64> {
        let (mut v, mut n) = (0u64, 8);
        let sub = if sub.is_empty() { vec![] } else { wide(sub) };
        let at = if sub.is_empty() { null() } else { sub.as_ptr() };
        (unsafe { RegGetValueW(self.0, at, wide(name).as_ptr(), 0x58, null_mut(), (&mut v as *mut u64).cast(), &mut n) } == 0).then_some(v)
    }
}

struct Game {
    name: String,
    store: &'static str,
    /// Unix seconds, 0 if never.
    played: u64,
    waits: bool,
    open: String,
}

fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if c.is_control() => o.push(' '),
            c => o.push(c),
        }
    }
    o + "\""
}
fn row(text: &str, sub: &str, side: &str, level: &str, open: &str) -> String {
    format!(r#"{{"text":{},"sub":{},"side":{},"level":"{level}","open":{}}}"#, quote(text), quote(sub), quote(side), quote(open))
}
fn section(title: &str, rows: &[String]) -> Option<String> {
    (!rows.is_empty()).then(|| format!(r#"{{"title":{},"rows":[{}]}}"#, quote(title), rows.join(",")))
}

/// Shortcuts: the bar opens files on a drive, but no addresses of other programs.
struct Links(PathBuf);
impl Links {
    fn put(&self, name: &str, url: &str) -> String {
        let f = self.0.join(format!("{name}.url"));
        if !f.exists() {
            let _ = std::fs::create_dir_all(&self.0);
            let _ = std::fs::write(&f, format!("[InternetShortcut]\r\nURL={url}\r\n"));
        }
        f.display().to_string()
    }
    /// For an app from the Store. Windows itself has to write that kind, which takes a moment, once.
    fn app(&self, id: &str) -> String {
        let plain = |c: char| c.is_ascii_alphanumeric() || "._-!".contains(c);
        if !id.chars().all(plain) {
            return String::new();
        }
        let f = self.0.join(format!("{}.lnk", id.replace('!', "_")));
        if !f.exists() {
            let _ = std::fs::create_dir_all(&self.0);
            let say = "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:GB_FILE);$s.TargetPath=\"$env:WINDIR\\explorer.exe\";$s.Arguments=\"shell:AppsFolder\\$env:GB_APP\";$s.Save()";
            let _ = Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", say]).env("GB_FILE", &f).env("GB_APP", id).stdout(Stdio::null()).creation_flags(NO_WINDOW).status();
        }
        f.display().to_string()
    }
}

/// Every value of a key in a file with one `"key" "value"` or `"key": "value"` on each line.
fn values<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = &'a str> {
    text.lines().filter_map(move |l| {
        let mut p = l.trim().split('"');
        (p.nth(1)?.eq_ignore_ascii_case(key)).then(|| p.nth(1)).flatten()
    })
}
fn value(text: &str, key: &str) -> String {
    values(text, key).next().unwrap_or_default().replace("\\\\", "\\")
}

fn steam(root: &Path, links: &Links, all: &mut Vec<Game>) {
    let list = std::fs::read_to_string(root.join("steamapps\\libraryfolders.vdf")).unwrap_or_default();
    for dir in values(&list, "path").map(|p| PathBuf::from(p.replace("\\\\", "\\")).join("steamapps")) {
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if f.extension().is_none_or(|e| e != "acf") {
                continue;
            }
            let Ok(t) = std::fs::read_to_string(&f) else { continue };
            let number = |k| value(&t, k).parse::<u64>().unwrap_or(0);
            let (id, name) = (number("appid"), value(&t, "name"));
            // 228980 is a set of shared files, not a game.
            if id != 0 && id != 228980 && !name.is_empty() {
                // 4 is installed; 2 on top of it means an update is due.
                let open = links.put(&id.to_string(), &format!("steam://rungameid/{id}"));
                all.push(Game { name: name.replace(['™', '®'], ""), store: "Steam", played: number("LastPlayed"), waits: number("StateFlags") & 2 != 0, open });
            }
        }
    }
}

/// What Windows remembers for its Game Bar: a program or app, and when it last ran.
fn seen() -> Vec<(String, u64)> {
    let Some(k) = Key::open(r"System\GameConfigStore\Children") else { return vec![] };
    let when = |c: &str| k.number(c, "LastAccessed").map_or(0, |t| (t / 10_000_000).saturating_sub(11_644_473_600));
    let what = |c: &str| k.text(c, "MatchedExeFullPath").or_else(|| Some(k.text(c, "UtmItemId")?.strip_prefix("P~")?.to_string()));
    k.children().iter().filter_map(|c| Some((what(c)?, when(c)))).collect()
}
fn xbox(seen: &[(String, u64)], links: &Links, all: &mut Vec<Game>) {
    let Some(k) = Key::open(r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages") else { return };
    for p in k.children() {
        // Name_Version_Architecture_Resource_Publisher
        let parts: Vec<_> = p.split('_').collect();
        let ([name, _, _, "", publisher], Some(root)) = (&parts[..], k.text(&p, "PackageRootFolder")) else { continue };
        let Ok(t) = std::fs::read_to_string(Path::new(&root).join("MicrosoftGame.config")) else { continue };
        let attribute = |tag: &str, a: &str| {
            let tag = &t[t.find(&format!("<{tag} "))?..];
            let tag = &tag[..tag.find('>')?];
            let v = &tag[tag.find(&format!(" {a}=\""))? + a.len() + 3..];
            Some(v[..v.find('"')?].to_string())
        };
        let Some(app) = attribute("Executable", "Id") else { continue };
        let id = format!("{name}_{publisher}!{app}");
        let title = k.text(&p, "DisplayName").filter(|n| !n.starts_with('@') && !n.starts_with("ms-resource")).or_else(|| attribute("ShellVisuals", "DefaultDisplayName"));
        let played = seen.iter().filter(|s| s.0.eq_ignore_ascii_case(&id)).map(|s| s.1).max().unwrap_or(0);
        all.push(Game { name: title.unwrap_or_else(|| name.to_string()), store: "Xbox", played, waits: false, open: links.app(&id) });
    }
}
/// The games of Epic, and those Windows has seen that belong to no shop we know.
fn others(seen: &[(String, u64)], links: &Links, all: &mut Vec<Game>) {
    let mut known = vec!["\\steamapps\\".to_string(), "\\windowsapps\\".into()];
    for f in std::fs::read_dir(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests").into_iter().flatten().flatten().map(|e| e.path()) {
        let Ok(t) = std::fs::read_to_string(&f) else { continue };
        let (name, app, main, dir) = (value(&t, "DisplayName"), value(&t, "AppName"), value(&t, "MainGameAppName"), value(&t, "InstallLocation").to_lowercase().replace('/', "\\"));
        if name.is_empty() || app.is_empty() || dir.is_empty() || !t.contains("\"games\"") || !main.is_empty() && main != app {
            continue;
        }
        let dir = dir.trim_end_matches('\\').to_string() + "\\";
        let played = seen.iter().filter(|s| s.0.to_lowercase().starts_with(&dir)).map(|s| s.1).max().unwrap_or(0);
        let url = format!("com.epicgames.launcher://apps/{}%3A{}%3A{app}?action=launch&silent=true", value(&t, "CatalogNamespace"), value(&t, "CatalogItemId"));
        let file: String = app.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        all.push(Game { name, store: "Epic", played, waits: false, open: links.put(&format!("epic-{file}"), &url) });
        known.push(dir);
    }
    for (exe, played) in seen {
        let (p, low) = (Path::new(exe), exe.to_lowercase());
        if !p.is_absolute() || known.iter().any(|k| low.contains(k.as_str())) || !p.is_file() {
            continue;
        }
        let dull = ["binaries", "win64", "win32", "bin", "bin64", "x64", "game"];
        let name = p.ancestors().skip(1).filter_map(|a| a.file_name()?.to_str()).find(|n| !dull.contains(&n.to_lowercase().as_str()));
        all.push(Game { name: name.unwrap_or("Game").into(), store: "PC", played: *played, waits: false, open: exe.clone() });
    }
}
fn ago(played: u64, now: u64) -> String {
    match now.saturating_sub(played) / 3600 {
        0 => "Just now".into(),
        h @ 1..=23 => format!("{h} h ago"),
        h => format!("{} d ago", h / 24),
    }
}

/// A text or number after `"key":`, in JSON whose strings we only show.
fn json(t: &str, key: &str) -> Option<String> {
    let v = t[t.find(&format!("\"{key}\":"))? + key.len() + 3..].trim_start();
    let Some(v) = v.strip_prefix('"') else { return Some(v.chars().take_while(|c| c.is_ascii_digit()).collect()) };
    let (mut units, mut c) = (vec![], v.chars());
    loop {
        match c.next()? {
            '"' => return Some(String::from_utf16_lossy(&units)),
            '\\' => match c.next()? {
                'u' => units.push(u16::from_str_radix(&c.by_ref().take(4).collect::<String>(), 16).ok()?),
                'n' | 't' | 'r' | 'b' | 'f' => units.push(32),
                e => units.extend(e.encode_utf16(&mut [0; 2]).iter()),
            },
            o => units.extend(o.encode_utf16(&mut [0; 2]).iter()),
        }
    }
}
/// Asks Steam. The key goes through a pipe, so it is in no command line and no address.
fn ask(key: &str, path: &str) -> Option<String> {
    let mut p = Command::new("curl.exe").args(["-q", "-s", "-f", "--max-time", "5", "-K", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(NO_WINDOW).spawn().ok()?;
    p.stdin.take()?.write_all(format!("url = \"https://api.steampowered.com/{path}\"\nheader = \"x-webapi-key: {key}\"\n").as_bytes()).ok()?;
    let o = p.wait_with_output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}
struct Friend {
    id: String,
    name: String,
    state: u8,
    game: Option<String>,
}
/// Who is signed in to Steam, or else who was last.
fn account(root: &Path) -> Option<u64> {
    if let Some(u) = Key::open(r"Software\Valve\Steam\ActiveProcess").and_then(|k| k.number("", "ActiveUser")).filter(|u| *u != 0) {
        return Some(u + 76561197960265728);
    }
    let t = std::fs::read_to_string(root.join("config\\loginusers.vdf")).ok()?;
    let (mut id, mut first) = (None, None);
    for l in t.lines().map(str::trim) {
        if let Some(n) = l.trim_matches('"').parse::<u64>().ok().filter(|n| *n > 76561197960265728) {
            id = Some(n);
            first = first.or(id);
        } else if value(l, "MostRecent") == "1" {
            return id;
        }
    }
    first
}
fn friends(key: &str, root: &Path) -> Option<Vec<Friend>> {
    let me = account(root)?;
    let list = ask(key, &format!("ISteamUser/GetFriendList/v1/?steamid={me}&relationship=friend"))?;
    let ids: Vec<_> = list.split("\"steamid\"").skip(1).filter_map(|s| json(&format!("\"steamid\"{s}"), "steamid")).filter(|i| i.bytes().all(|b| b.is_ascii_digit())).collect();
    let mut all = vec![];
    for some in ids.chunks(100).take(5) {
        let t = ask(key, &format!("ISteamUser/GetPlayerSummaries/v2/?steamids={}", some.join(",")))?;
        for s in t.split("\"steamid\"").skip(1) {
            let s = format!("\"steamid\"{s}");
            let state = json(&s, "personastate").and_then(|v| v.parse().ok()).unwrap_or(0);
            if let (Some(id), Some(name), 1..) = (json(&s, "steamid"), json(&s, "personaname"), state) {
                all.push(Friend { id, name, state, game: json(&s, "gameextrainfo") });
            }
        }
    }
    all.sort_by_key(|f| (f.game.is_none(), f.state != 1, f.name.to_lowercase()));
    Some(all)
}

fn free(drive: char) -> Option<(f64, f64)> {
    let path = wide(&format!("{drive}:\\"));
    let (mut f, mut t, mut a) = (0, 0, 0);
    (unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut f, &mut t, &mut a) } != 0).then_some((f as f64 / GB, t as f64 / GB))
}
/// Temperature, load, memory used and total, power.
fn card() -> Option<Vec<f64>> {
    let q = "--query-gpu=temperature.gpu,utilization.gpu,memory.used,memory.total,power.draw";
    let o = Command::new("nvidia-smi").args([q, "--format=csv,noheader,nounits"]).creation_flags(NO_WINDOW).output().ok()?;
    let v: Vec<f64> = String::from_utf8_lossy(&o.stdout).lines().next()?.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect();
    (v.len() == 5 && v[0].is_finite()).then_some(v)
}

fn centre(data: &Path, root: &Path) -> String {
    let links = Links(data.join("games"));
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (seen, mut games) = (seen(), vec![]);
    steam(root, &links, &mut games);
    xbox(&seen, &links, &mut games);
    others(&seen, &links, &mut games);
    games.retain(|g| g.played > 0);
    games.sort_by(|a, b| b.played.cmp(&a.played));
    let mut names = std::collections::HashSet::new();
    games.retain(|g| names.insert(g.name.to_lowercase()));
    let played: Vec<_> = games
        .iter()
        .take(8)
        .map(|g| {
            let (sub, level) = if g.waits { ("Update waiting", "warn") } else { ("", "good") };
            row(&g.name, sub, &format!("{} · {}", g.store, ago(g.played, now)), level, &g.open)
        })
        .collect();

    let list = links.put("steam-friends", "steam://open/friends");
    let key = std::fs::read_to_string(data.join("steam-key.txt")).ok().map(|k| k.trim_start_matches('\u{feff}').trim().to_string());
    let mut label = "Gaming".to_string();
    let there = match key.filter(|k| k.len() == 32 && k.bytes().all(|b| b.is_ascii_hexdigit())) {
        None => vec![row("See who is online", "", "Steam", "none", &list)],
        Some(k) => match friends(&k, root) {
            None => vec![row("Steam did not answer", "", "", "warn", &list)],
            Some(f) if f.is_empty() => vec![row("Nobody is online", "", "Steam", "none", &list)],
            Some(f) => {
                label = format!("Gaming · {} online", f.len());
                let state = |f: &Friend| f.game.clone().unwrap_or_else(|| ["Online", "Busy", "Away", "Away"].get(f.state as usize - 1).unwrap_or(&"Online").to_string());
                f.iter().take(8).map(|f| row(&f.name, "", &state(f), if f.game.is_some() || f.state == 1 { "good" } else { "none" }, &links.put(&format!("friend-{}", f.id), &format!("steam://friends/message/{}", f.id)))).collect()
            }
        },
    };
    let link = |l: &str, open: &str| format!(r#"{{"label":{},"open":{}}}"#, quote(l), quote(open));
    let buttons = [link("Discord", &links.put("discord", "discord://-/channels/@me")), link("Friends", &list), link("Xbox", &links.app(XBOX_APP))];
    let parts: Vec<_> = [section("Recently played", &played), section("Friends", &there)].into_iter().flatten().collect();
    format!(r#"{{"title":"Gaming","label":{},"level":"good","sections":[{}],"links":[{}]}}"#, quote(&label), parts.join(","), buttons.join(","))
}
fn machine() -> String {
    let mut worst = 0;
    let mut level = |n: usize| {
        worst = worst.max(n);
        ["good", "warn", "bad"][n]
    };
    let mut label = "Drives".to_string();
    let mut gpu = vec![];
    if let Some(v) = card() {
        label = format!("GPU {:.0}°C", v[0]);
        gpu.push(row("Temperature", "", &format!("{:.0}°C", v[0]), level(if v[0] >= 88.0 { 2 } else { (v[0] >= 82.0) as usize }), ""));
        gpu.push(row("Load", "", &format!("{:.0}%", v[1]), "good", ""));
        gpu.push(row("Video memory", "", &format!("{:.1} of {:.0} GB", v[2] / 1024.0, v[3] / 1024.0), level((v[2] / v[3] > 0.92) as usize), ""));
        if v[4].is_finite() {
            gpu.push(row("Power", "", &format!("{:.0} W", v[4]), "good", ""));
        }
    }
    let drives: Vec<_> = ('C'..='Z')
        .filter_map(|d| free(d).map(|f| (d, f)))
        .map(|(d, (f, t))| row(&format!("Drive {d}:"), "", &format!("{f:.0} of {t:.0} GB free"), level(if f < 10.0 { 2 } else { (f < 25.0) as usize }), &format!("{d}:\\")))
        .collect();
    let parts: Vec<_> = [section("Graphics card", &gpu), section("Space", &drives)].into_iter().flatten().collect();
    format!(r#"{{"title":"This PC","label":{},"level":"{}","sections":[{}]}}"#, quote(&label), ["good", "warn", "bad"][worst], parts.join(","))
}

fn main() {
    let root = std::env::args().nth(1).unwrap_or_else(|| r"C:\Program Files (x86)\Steam".into());
    let data = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Smooth");
    println!(r#"{{"work":{},"health":{}}}"#, centre(&data, Path::new(&root)), machine());
}
