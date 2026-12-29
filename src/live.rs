//! Process-local directory notifications. No service, driver or open network ports.
use crate::{
    crawl::can_descend,
    locations::{Locations, hidden},
    search::Hit,
};
use anyhow::{Result, bail};
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io,
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_IO_PENDING, WAIT_OBJECT_0},
    Storage::FileSystem::*,
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
    },
};

fn event() -> io::Result<OwnedHandle> {
    // SAFETY: an unnamed manual-reset event, exclusively owned until dropped.
    unsafe {
        let handle = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(handle))
    }
}

const CAP: usize = 16_384;
const MAX_BYTES: usize = 5 << 20;
type Event = (PathBuf, Option<bool>);

fn notify(
    root: &Path,
    tx: SyncSender<(PathBuf, bool)>,
    missed: &AtomicBool,
    stop: &OwnedHandle,
    ready: mpsc::Sender<()>,
) -> Result<()> {
    let mut ready = Some(ready);
    let file = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED)
        .open(root)?;
    let done = event()?;
    let handles = [stop.as_raw_handle(), done.as_raw_handle()];
    let mut buf = vec![0u32; 16384];
    loop {
        let mut size = 0;
        // SAFETY: buffer, event and OVERLAPPED stay alive until completion, including
        // cancellation when the user switches to a different set of folders.
        unsafe {
            let mut op = OVERLAPPED {
                hEvent: done.as_raw_handle(),
                ..Default::default()
            };
            let handle = file.as_raw_handle();
            if ReadDirectoryChangesW(
                handle,
                buf.as_mut_ptr().cast(),
                (buf.len() * 4) as u32,
                1,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME,
                std::ptr::null_mut(),
                &mut op,
                None,
            ) == 0
            {
                let err = io::Error::last_os_error();
                if err.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                    return Err(err.into());
                }
            }
            // Close this reader's startup token only once Windows has armed it.
            drop(ready.take());
            let signal = WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE);
            if signal != WAIT_OBJECT_0 + 1 {
                CancelIoEx(handle, &op);
                GetOverlappedResult(handle, &op, &mut size, 1);
                if signal == WAIT_OBJECT_0 {
                    return Ok(());
                }
                bail!("watch event wait failed");
            }
            if GetOverlappedResult(handle, &op, &mut size, 1) == 0 {
                return Err(io::Error::last_os_error().into());
            }
        }
        if size == 0 {
            missed.store(true, Ordering::Relaxed);
            continue;
        }
        let mut i = 0usize;
        loop {
            if i * 4 + 12 > size as usize {
                bail!("short directory change notification");
            }
            let next = buf[i] as usize;
            let action = buf[i + 1];
            let bytes = buf[i + 2] as usize;
            if !bytes.is_multiple_of(2) || i * 4 + 12 + bytes > size as usize {
                bail!("invalid change notification");
            }
            // SAFETY: the length is in bytes and the checked filename starts 3 DWORDs in.
            let name = unsafe {
                std::slice::from_raw_parts(buf.as_ptr().add(i + 3).cast::<u16>(), bytes / 2)
            };
            if let Ok(name) = String::from_utf16(name) {
                let removed = matches!(action, FILE_ACTION_REMOVED | FILE_ACTION_RENAMED_OLD_NAME);
                if tx.try_send((root.join(name), removed)).is_err() {
                    missed.store(true, Ordering::Relaxed);
                }
            }
            if next == 0 {
                break;
            }
            if next < 12 || !next.is_multiple_of(4) {
                bail!("invalid notification offset");
            }
            i += next / 4;
        }
    }
}

// Do disk work off both the notification thread and the search thread. A moved-in
// directory generates only one event, so its children need to be enumerated here.
fn expand(
    path: PathBuf,
    removed: bool,
    home: &Path,
    excluded: &[PathBuf],
    tx: &SyncSender<Event>,
    missed: &AtomicBool,
) {
    if path.starts_with(home) || hidden(&path, excluded) {
        return;
    }
    if removed {
        if tx.try_send((path, None)).is_err() {
            missed.store(true, Ordering::Relaxed);
        }
        return;
    }
    let mut queue = vec![path];
    let mut budget = CAP;
    while let Some(p) = queue.pop() {
        let Ok(metadata) = p.symlink_metadata() else {
            continue;
        };
        if can_descend(&metadata)
            && let Ok(dir) = p.read_dir()
        {
            for child in dir.flatten() {
                if budget == 0 {
                    missed.store(true, Ordering::Relaxed);
                    break;
                }
                if child.file_name().to_str().is_some()
                    && child.path() != home
                    && !hidden(&child.path(), excluded)
                {
                    queue.push(child.path());
                    budget -= 1;
                }
            }
        }
        if tx.try_send((p, Some(metadata.is_dir()))).is_err() {
            missed.store(true, Ordering::Relaxed);
            return;
        }
    }
}

pub struct Live {
    stop: Arc<OwnedHandle>,
    events: Receiver<Event>,
    missed: Arc<AtomicBool>,
    pub hits: Vec<Hit>,
    dest: PathBuf,
    last_save: Instant,
    dirty: bool,
}

impl Live {
    pub fn rebase(&mut self, dest: &Path) {
        self.dest = dest.to_owned();
        self.hits.clear();
        self.missed.store(false, Ordering::Relaxed);
        self.load_updates();
        self.dirty = false;
    }
    fn load_updates(&mut self) {
        let file = self.dest.join("updates.json");
        if file.exists() {
            match fs::read(file)
                .ok()
                .and_then(|s| serde_json::from_slice::<(bool, Vec<Hit>)>(&s).ok())
            {
                Some((lost, hits)) if hits.len() <= CAP => {
                    if lost {
                        self.missed.store(true, Ordering::Relaxed);
                    }
                    self.hits = hits;
                }
                _ => self.missed.store(true, Ordering::Relaxed),
            }
        }
    }
    pub fn start(locations: &Locations, home: &Path, dest: &Path) -> Result<Self> {
        let stop = Arc::new(event()?);
        let missed = Arc::new(AtomicBool::new(false));
        let (source, paths) = mpsc::sync_channel(4096);
        let (output, events) = mpsc::sync_channel(CAP);
        let (starting, started) = mpsc::channel();
        for root in &locations.roots {
            let ready = starting.clone();
            let stop = stop.clone();
            let root = root.clone();
            let sender = source.clone();
            let flag = missed.clone();
            thread::spawn(move || {
                if let Err(e) = notify(&root, sender, &flag, &stop, ready) {
                    eprintln!("Cannot watch {}: {e}", root.display());
                    flag.store(true, Ordering::Relaxed);
                }
            });
        }
        drop(source);
        drop(starting);
        // Don't return the first page or start crawling before the readers
        // are ready. A disconnected volume must not stall the other roots.
        if started.recv_timeout(Duration::from_secs(2)) == Err(mpsc::RecvTimeoutError::Timeout) {
            missed.store(true, Ordering::Relaxed);
        }
        let flag = missed.clone();
        let home = home.to_owned();
        let excluded = locations.excluded.clone();
        thread::spawn(move || {
            for (path, removed) in paths {
                expand(path, removed, &home, &excluded, &output, &flag);
            }
        });
        let mut live = Self {
            stop,
            events,
            missed,
            hits: vec![],
            dest: dest.to_owned(),
            last_save: Instant::now(),
            dirty: false,
        };
        live.load_updates();
        Ok(live)
    }

    pub fn missed(&self) -> bool {
        self.missed.load(Ordering::Relaxed)
    }

    pub fn poll(&mut self) {
        let batch: HashMap<_, _> = self.events.try_iter().take(CAP).collect();
        if !batch.is_empty() {
            self.hits.retain(|(p, _)| !batch.contains_key(p));
            self.hits
                .extend(batch.into_iter().filter_map(|(p, d)| d.map(|dir| (p, dir))));
            let mut bytes = 0;
            let keep = self
                .hits
                .iter()
                .rev()
                .take(CAP)
                .take_while(|(p, _)| {
                    bytes += p.as_os_str().len();
                    bytes <= MAX_BYTES
                })
                .count();
            if self.hits.len() > keep {
                self.hits.drain(..self.hits.len() - keep);
                self.missed.store(true, Ordering::Relaxed);
            }
            self.dirty = true;
        }
        if self.dirty && self.last_save.elapsed() > Duration::from_secs(60) && self.save().is_err()
        {
            self.missed.store(true, Ordering::Relaxed);
        }
    }

    pub fn save(&mut self) -> Result<()> {
        if !self.dirty && !self.missed() {
            return Ok(());
        }
        let file = self
            .dest
            .join(format!("updates-{}.tmp", std::process::id()));
        fs::write(&file, serde_json::to_vec(&(self.missed(), &self.hits))?)?;
        fs::rename(file, self.dest.join("updates.json"))?;
        self.last_save = Instant::now();
        self.dirty = false;
        Ok(())
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        // Readers hold their own references until all pending I/O is drained.
        unsafe {
            SetEvent(self.stop.as_raw_handle());
        }
    }
}
