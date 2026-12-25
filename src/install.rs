//! Downloading the poker model. Every file is pinned by its SHA-256.

use crate::config::{Settings, home, write};
use crate::problem::{Problem, Res, problem};
use ring::digest::{Context, SHA256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Model {
    pub name: &'static str,
    pub file: &'static str,
    /// The bet sizes it was trained with.
    pub sizing: &'static str,
    /// In bytes, rounded.
    pub size: f64,
    pub sha: &'static str,
    pub parts: &'static [&'static str],
    pub repo: &'static str,
}

const FIRST: &str = "https://huggingface.co/markokraemer/sharingan-1/resolve/main/";
const SECOND: &str = "https://huggingface.co/markokraemer/sharingan-2/resolve/main/";
const TABLES: (&str, &str) = ("buckets-200.tar", "72c46597e63c6a245037d65989e72e8d03e76078aa758f149a9b2c61694227bc");
/// No part of any model is larger.
const PART: f64 = 27e9;

pub const MODELS: [Model; 5] = [
    Model {
        name: "small",
        file: "B-local-2e10.plcp",
        sizing: "local",
        size: 28.3e9,
        sha: "cac8885131607607292f82794d870df4cb008a64a36863e0c2f105881151a264",
        parts: &[
            "abf7c46f7076ff3ac44fc98564e1a38928932cae1c3b7a0842169a26152763f2",
            "1f6f79cb4e3f787c6966cd8f0d749e3060fa9448f82b7d2bff581c975b9198e4",
        ],
        repo: FIRST,
    },
    Model {
        name: "sharingan-1",
        file: "sharingan-1.plcp",
        sizing: "medium",
        size: 124.7e9,
        sha: "2a4484f6fabf61470a67c941552f5a97c6f6474e14ea010ef94a41d7b5861300",
        parts: &[
            "79cc970548cccab781d914a4a3bfb26e54b23e2ae3cf38c61f732eab93817fe8",
            "7d30b5f3d005f5edc321c422c5e1fb26c6ac00a133fda5393c1532cbde504613",
            "256e0f0d2de325e50941346aa74fdb3a79b611378ad7aa82c9c4105d6bbad6f4",
            "b20c62167677da6bfc5fbeaf930fa9259cdee0a960e72ec9c3da2562cc69d982",
            "fdfdf0bf0abc5c595bdf4897ebbd9eb590a6f41a4dcca8fd5c7dba2e0ebe3bd8",
        ],
        repo: FIRST,
    },
    Model {
        name: "medium",
        file: "C-medium-4.77e10.plcp",
        sizing: "medium",
        size: 141.7e9,
        sha: "8dfd9c25b95cb731b80107dc85ebd2ccc925c0c9b1e7998ad1d5344bfb629c88",
        parts: &[
            "2a8a981b05084780fc81ac5a01d6bb4bc892aa03d87c2f9e6c53b48e23b7d7c9",
            "2587d7ca354dd685bcb08739d6a22b8355c32bae61ac9619c435aa4e96263c51",
            "0e143fad9688307be1d16ec54adc15a80479f3e3a164176bf7816292e294f940",
            "62abb6960400ace09f5972cfb1b653a0b66f216989b572adbbe47d063736404c",
            "be027c4a7dacfbb16ea89c0b9890b67217e933a80aa3202dec98956a5b8375f5",
            "2fcdb74aeb7e3f8c55fad674193176839b17990def2ce1a518fe1a24fd2f2fa2",
        ],
        repo: FIRST,
    },
    Model {
        name: "paper",
        file: "A-paper-2e10.plcp",
        sizing: "paper",
        size: 186.9e9,
        sha: "d8fef0aa311dcf6f8870ba8d88bcd7feb549f4b5ca1e33e197ce903ad54658b9",
        parts: &[
            "688e5f4306d1f74e838d843ee78d00f2b8309e86f3b387df8ebd617e07239e44",
            "5246847528451f0d991fcd1162f292af129f6de45c2559facfe9a5f458e1f179",
            "1a496461d12ab19087c464339f219f4f621fe9f9b2cbdfbf90a3e79cad6f447f",
            "138219f7d1ea32911610c7e064a91cf760d124c5d16df60c4c144b92d2dbf61b",
            "9706166ebff1b41ef3b94cbdb32eb5d3f781aa89aa4491534b5626eac96eb62e",
            "cd5d6f79d471598f701bdbff59ec4f34d35cf220ceed05f130d022e048442e82",
            "d43fa2ee108b8062d0bb64c9a597daeb8f6ba232cc9abfe98a64b72ca94dc460",
        ],
        repo: FIRST,
    },
    Model {
        name: "sharingan-2",
        file: "sharingan-2.plcp",
        sizing: "medium",
        size: 169.9e9,
        sha: "0f57b29605cb0fc5f2ecf4c1fcb266df6321d8459784b1577a30d54bb94c5b8f",
        parts: &[
            "16219a1d8dcf1f25370a3a619e98fa89eb416880d62124fb0d16ee4ddcddd4ea",
            "241e984e5741c2ad5e1d3b7f8ddaf8f73bded3859fd5d77ffd68655158148aff",
            "4a0b8496dda0337a0808dac0db08a5a6d0318fdb7c16873340ada10023423516",
            "12de1612b348433a0a64942f32e37c5cb10d9786b4a17aa1cc22331651c66714",
            "e2c27f2a3cf0f3f10e9745437d39f207776fbcda4c8d6e3bd504c2ecd95d4424",
            "523af7ea0a676a89b753d7cbf869215afa9cb959186bf5b9c6e1f461f43f2128",
            "bf370d0be79bf50ef1a783c5509d6e0137af859773317f7b50bd41ddcd22bee5",
        ],
        repo: SECOND,
    },
];

pub fn find(name: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.name == name)
}

/// The files that the settings ask for.
pub struct Files {
    pub model: PathBuf,
    pub tables: PathBuf,
    pub sizing: String,
}

impl Files {
    pub fn new(settings: &Settings) -> Res<Self> {
        let folder = home().join("models");
        let known = find(&settings.model);
        let model = known.map_or_else(|| PathBuf::from(&settings.model), |m| folder.join(m.file));
        let same_file = MODELS.iter().find(|m| model.file_name().is_some_and(|f| f == m.file));
        let trained = known.or(same_file).map(|m| m.sizing.to_string());
        let sizing = trained.or_else(|| settings.sizing.clone()).ok_or_else(|| {
            problem("Your own model file also needs the setting sizing: the bet sizes it was trained with.")
        })?;
        let tables = settings.tables.as_ref().map_or_else(|| folder.join("buckets-200"), PathBuf::from);
        Ok(Self { model, tables, sizing })
    }

    pub fn missing(&self) -> Vec<&'static str> {
        let parts = [("poker model", self.model.is_file()), ("card tables", whole(&self.tables))];
        parts.into_iter().filter(|p| !p.1).map(|p| p.0).collect()
    }
}

/// Whether all card tables are there.
fn whole(tables: &Path) -> bool {
    ["meta.txt", "flop.u16", "turn.u16", "river.u16"].iter().all(|name| tables.join(name).is_file())
}

/// Hears how far a long step is: its name, the bytes done and the bytes in all.
pub type Progress<'a> = &'a (dyn Fn(&str, u64, u64) + Sync);

pub fn sha256(path: &Path, title: &str, progress: Progress) -> Res<String> {
    let mut file = File::open(path)?;
    let total = file.metadata()?.len();
    let (mut sum, mut done) = (Context::new(&SHA256), 0);
    let mut block = vec![0; 1 << 22];
    loop {
        let n = file.read(&mut block)?;
        if n == 0 {
            break;
        }
        sum.update(&block[..n]);
        done += n as u64;
        progress(title, done, total);
    }
    Ok(sum.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect())
}

/// Downloads a file, and goes on where it was if the connection breaks or the program was stopped.
pub fn fetch(url: &str, to: &Path, title: &str, progress: Progress) -> Res<()> {
    fs::create_dir_all(to.parent().unwrap_or(Path::new(".")))?;
    let mut name = to.as_os_str().to_owned();
    name.push(".download");
    let part = PathBuf::from(name);
    let shown = to.file_name().unwrap_or_default().to_string_lossy();
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .user_agent("offsuit-pilot")
        .build();
    let mut failed = 0;
    while failed < 12 {
        let have = part.metadata().map_or(0, |m| m.len());
        let request = agent.get(url).set("Range", &format!("bytes={have}-"));
        match request.call() {
            Ok(reply) => {
                let range = format!("bytes {have}-");
                let goes_on =
                    reply.status() == 206 && reply.header("Content-Range").is_none_or(|r| r.trim().starts_with(&range));
                if reply.status() == 206 && !goes_on {
                    failed += 1;
                    continue; // another part of the file than was asked for
                }
                let size = reply.header("Content-Length").and_then(|n| n.parse::<u64>().ok());
                let mut file = OpenOptions::new().create(true).append(true).open(&part)?;
                let mut done = if goes_on { have } else { 0 };
                file.set_len(done)?;
                let total = size.map(|n| n + done);
                let before = done;
                let mut body = reply.into_reader();
                let mut block = vec![0; 1 << 20];
                let mut broken = false;
                loop {
                    let n = match body.read(&mut block) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(_) => {
                            broken = true;
                            break;
                        }
                    };
                    file.write_all(&block[..n]).map_err(|_| full(&part))?;
                    done += n as u64;
                    progress(title, done, total.unwrap_or(0));
                }
                if total.map_or(!broken, |t| done >= t) {
                    file.sync_all()?;
                    return Ok(fs::rename(&part, to)?);
                }
                if done > before {
                    failed = 0;
                    continue;
                }
            }
            Err(ureq::Error::Status(416, _)) if have > 0 => return Ok(fs::rename(&part, to)?), // nothing is left
            Err(ureq::Error::Status(code, _)) if code < 500 && code != 429 => {
                return Err(Problem(format!("{shown} could not be downloaded: the server said {code}.")));
            }
            Err(_) => {}
        }
        failed += 1;
        std::thread::sleep(Duration::from_millis(if cfg!(test) { 1 } else { 500 << failed.min(6) }));
    }
    Err(Problem(format!("The download of {shown} keeps stopping. Run setup again: it goes on from where it was.")))
}

fn full(path: &Path) -> Problem {
    Problem(format!("{} could not be written. Is the disk full?", path.display()))
}

/// Downloads a file and makes sure that it is the right one.
pub fn checked(url: &str, to: &Path, sha: &str, progress: Progress) -> Res<()> {
    let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if !to.exists() {
        fetch(url, to, &format!("Downloading {name}"), progress)?;
    }
    if sha256(to, &format!("Checking {name}"), progress)? != sha {
        fs::remove_file(to)?;
        return Err(Problem(format!("{name} was damaged on the way. Run setup again to download it again.")));
    }
    Ok(())
}

/// The models come in parts. Each one is appended to the first and deleted, so only one part has to fit twice.
pub fn model(model: &Model, folder: &Path, repo: &str, progress: Progress) -> Res<()> {
    let target = folder.join(model.file);
    if target.exists() {
        return Ok(());
    }
    let whole = folder.join(format!("{}.joining", model.file));
    let notes = folder.join(format!("{}.joined", model.file));
    let part = |k: usize| format!("{}.part-{k:02}", model.file);
    // The notes hold how many parts are joined, and their size, so that an interrupted join can be repeated.
    let read = || -> Option<(usize, u64)> {
        let text = fs::read_to_string(&notes).ok()?;
        let (parts, size) = text.trim().split_once(' ')?;
        Some((parts.parse().ok()?, size.parse().ok()?))
    };
    let (mut joined, mut size) = read().unwrap_or((0, 0));
    if joined == 1 && !whole.exists() && folder.join(part(0)).exists() {
        fs::rename(folder.join(part(0)), &whole)?;
    }
    if joined > 0 && whole.metadata().map_or(0, |m| m.len()) < size {
        joined = 0;
    }
    for (k, sha) in model.parts.iter().enumerate().skip(joined) {
        let path = folder.join(part(k));
        checked(&format!("{repo}{}", part(k)), &path, sha, progress)?;
        let more = path.metadata()?.len();
        if k == 0 {
            size = more;
            write(&notes, &format!("1 {size}"))?;
            fs::rename(&path, &whole)?;
            continue;
        }
        progress(&format!("Joining {}", part(k)), 0, 0);
        let mut out = OpenOptions::new().write(true).open(&whole)?;
        out.set_len(size)?;
        out.seek(SeekFrom::End(0))?;
        std::io::copy(&mut File::open(&path)?, &mut out).map_err(|_| full(&whole))?;
        out.sync_all()?;
        size += more;
        write(&notes, &format!("{} {size}", k + 1))?;
        fs::remove_file(&path)?;
    }
    let right = sha256(&whole, "Checking the whole model", progress)? == model.sha;
    if right {
        fs::rename(&whole, &target)?;
    } else {
        fs::remove_file(&whole)?;
    }
    fs::remove_file(&notes)?;
    for k in 0..model.parts.len() {
        let _ = fs::remove_file(folder.join(part(k))); // left behind if the program was stopped while joining it
    }
    if right { Ok(()) } else { Err(problem("The model was damaged while joining its parts. Run setup again.")) }
}

fn tables(folder: &Path, progress: Progress) -> Res<()> {
    if whole(&folder.join("buckets-200")) {
        return Ok(());
    }
    let archive = folder.join(TABLES.0);
    checked(&format!("{FIRST}{}", TABLES.0), &archive, TABLES.1, progress)?;
    let fresh = folder.join("unpacking");
    let _ = fs::remove_dir_all(&fresh);
    tar::Archive::new(File::open(&archive)?).unpack(&fresh)?;
    let _ = fs::remove_dir_all(folder.join("buckets-200"));
    fs::rename(fresh.join("buckets-200"), folder.join("buckets-200"))?;
    fs::remove_dir_all(fresh)?;
    Ok(fs::remove_file(archive)?)
}

/// How much still has to be downloaded, and how much free space that needs, in bytes.
pub fn needed(settings: &Settings) -> Option<(f64, f64)> {
    let model = find(&settings.model)?;
    let folder = home().join("models");
    if folder.join(model.file).exists() {
        return None;
    }
    let mine = |f: &fs::DirEntry| f.file_name().to_string_lossy().starts_with(model.file);
    let have: u64 = fs::read_dir(&folder)
        .map(|all| all.flatten().filter(mine).filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum())
        .unwrap_or(0);
    let left = (model.size - have as f64).max(0.0);
    // While a part is joined to the others it is there twice. All but the last have the same size.
    let twice = if model.parts.len() > 1 { PART.min(model.size - PART).max(0.0) } else { 0.0 };
    Some((left, left + twice.max(1e9)))
}

/// Free space on the disk that holds this folder, or will hold it.
pub fn free_space(folder: &Path) -> Option<f64> {
    use std::os::unix::ffi::OsStrExt;
    let exists = folder.ancestors().find(|p| p.exists())?;
    let path = std::ffi::CString::new(exists.as_os_str().as_bytes()).ok()?;
    let mut out = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path ends with a zero, and `out` is only read when the call says that it was filled in.
    let out = unsafe {
        if libc::statvfs(path.as_ptr(), out.as_mut_ptr()) != 0 {
            return None;
        }
        out.assume_init()
    };
    Some(out.f_bavail as f64 * out.f_frsize as f64)
}

/// Gets everything that the settings ask for and that is not there yet.
pub fn engine(settings: &Settings, progress: Progress) -> Res<()> {
    let folder = home().join("models");
    let files = Files::new(settings)?;
    fs::create_dir_all(&folder)?;
    let lock = File::create(folder.join(".lock"))?;
    if lock.try_lock().is_err() {
        return Err(problem("Another setup is downloading already. Let that one finish."));
    }
    if settings.tables.is_none() {
        tables(&folder, progress)?;
    } else if !whole(&files.tables) {
        return Err(Problem(format!("{} is not the folder buckets-200.", files.tables.display())));
    }
    match find(&settings.model) {
        Some(known) => model(known, &folder, known.repo, progress),
        None if files.model.is_file() => Ok(()),
        None => Err(Problem(format!("There is no model at {}.", files.model.display()))),
    }
}
