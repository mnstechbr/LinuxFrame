use crate::{invalid, inventory::Snapshot};
use memchr::memmem;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    fs::{self, File},
    io,
    os::unix::fs::{FileExt, MetadataExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

pub const MAX_BODY: usize = 64 * 1024 * 1024;
const MIN_BODY: usize = 4 * 1024;
const CLIENT_SIZE: usize = 192;
const QUEUE_SIZE: usize = 32;
const ENTRY_SIZE: usize = 256;
const LINK_OFFSET: u64 = 24;
static STOPPED: AtomicBool = AtomicBool::new(false);

extern "C" fn stop(_: libc::c_int) {
    STOPPED.store(true, Ordering::Relaxed);
}

pub fn install_interrupt_handler() -> io::Result<()> {
    // The handler performs only one lock-free atomic store.
    if unsafe { libc::signal(libc::SIGINT, stop as *const () as libc::sighandler_t) } == libc::SIG_ERR {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn stopped() -> bool {
    STOPPED.load(Ordering::Relaxed)
}

pub fn find_process() -> io::Result<Option<PathBuf>> {
    // getuid has no pointer arguments and matches the Python collector's ownership check.
    let uid = unsafe { libc::getuid() };
    let mut matches = None;
    for entry in fs::read_dir("/proc")?.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|name| name.parse::<u32>().ok()) else { continue };
        let path = entry.path();
        if !entry.metadata().is_ok_and(|metadata| metadata.uid() == uid) {
            continue;
        }
        if !fs::read_to_string(path.join("comm")).is_ok_and(|name| {
            matches!(name.trim().to_ascii_lowercase().as_str(), "warframe.x64.ex" | "warframe.x64.exe")
        }) {
            continue;
        }
        if matches.as_ref().is_none_or(|(prior, _)| pid < *prior) {
            matches = Some((pid, path));
        }
    }
    Ok(matches.map(|(_, path)| path))
}

struct Region {
    start: u64,
    end: u64,
    writable: bool,
    path: String,
}

impl Region {
    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split_whitespace();
        let (start, end) = fields.next()?.split_once('-')?;
        let writable = fields.next()?.starts_with("rw");
        let path = fields.skip(3).collect::<Vec<_>>().join(" ");
        Some(Self {
            start: u64::from_str_radix(start, 16).ok()?,
            end: u64::from_str_radix(end, 16).ok()?,
            writable,
            path,
        })
    }
}

struct ProcessMemory {
    process: PathBuf,
    start: String,
    regions: Vec<Region>,
    memory: File,
}

fn process_start_time(process: &Path) -> io::Result<String> {
    let stat = fs::read_to_string(process.join("stat"))?;
    stat.rsplit_once(") ")
        .and_then(|(_, fields)| fields.split_whitespace().nth(19))
        .map(str::to_owned)
        .ok_or_else(|| invalid("Horário de início ausente no processo"))
}

fn word(data: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(data.get(offset..offset + 8)?.try_into().ok()?))
}

fn dword(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(offset..offset + 4)?.try_into().ok()?))
}

impl ProcessMemory {
    fn open(process: &Path) -> io::Result<Self> {
        let start = process_start_time(process)?;
        let regions = fs::read_to_string(process.join("maps"))?.lines().filter_map(Region::parse).collect();
        let memory = File::open(process.join("mem"))?;
        Ok(Self { process: process.to_owned(), start, regions, memory })
    }

    fn alive(&self) -> bool {
        process_start_time(&self.process).is_ok_and(|start| start == self.start)
    }

    fn read(&self, address: u64, buffer: &mut [u8]) -> usize {
        if address == 0 || address >= 1 << 47 {
            return 0;
        }
        self.memory.read_at(buffer, address).unwrap_or_default()
    }

    fn pointer(&self, address: u64) -> u64 {
        let mut buffer = [0; 8];
        if self.read(address, &mut buffer) == buffer.len() {
            u64::from_le_bytes(buffer)
        } else {
            0
        }
    }

    fn in_heap(&self, address: u64) -> bool {
        if address == 0 || address % 8 != 0 {
            return false;
        }
        let split = self.regions.partition_point(|region| region.start <= address);
        split.checked_sub(1).is_some_and(|index| {
            let region = &self.regions[index];
            address < region.end && region.writable && (
                region.path.is_empty() || ["[heap]", "[anon:", "/memfd:"].iter().any(|prefix| region.path.starts_with(prefix))
            )
        })
    }

    fn image_range(&self) -> Option<(u64, u64)> {
        let image = self.regions.iter().find(|region| region.path.to_ascii_lowercase().ends_with("/warframe.x64.exe"))?;
        let mut header = [0; 4096];
        let size = self.read(image.start, &mut header);
        let data = &header[..size];
        if !data.starts_with(b"MZ") {
            return None;
        }
        let pe = dword(data, 60)? as usize;
        if data.get(pe..pe + 4)? != b"PE\0\0" {
            return None;
        }
        let end = image.start.checked_add(u64::from(dword(data, pe + 80)?))?;
        Some((image.start, end))
    }

    fn locate(&self) -> BTreeMap<u64, Vec<usize>> {
        let mut result = BTreeMap::new();
        let Some((image_start, image_end)) = self.image_range() else { return result };
        let mut checked = HashSet::new();
        let mut header = [0; CLIENT_SIZE];
        for region in &self.regions {
            if !region.writable || !(image_start..image_end).contains(&region.start) {
                continue;
            }
            let mut data = vec![0; (region.end.min(image_end) - region.start) as usize];
            let size = self.read(region.start, &mut data);
            for (index, bytes) in data[..size].chunks_exact(8).enumerate() {
                let address = u64::from_le_bytes(bytes.try_into().expect("chunk com oito bytes"));
                if !self.in_heap(address) || !checked.insert(address) || self.read(address, &mut header) != CLIENT_SIZE {
                    continue;
                }
                let (next, previous) = (word(&header, 24).unwrap_or_default(), word(&header, 32).unwrap_or_default());
                let head = address + LINK_OFFSET;
                if !((next == head && previous == head) || (
                    self.in_heap(next) && self.in_heap(previous)
                    && self.pointer(next + 8) == head && self.pointer(previous) == head
                )) {
                    continue;
                }
                let offsets: Vec<_> = (0..=CLIENT_SIZE - QUEUE_SIZE).step_by(8)
                    .filter(|&index| Queue::parse(&header, index).is_some_and(|queue| self.in_heap(queue.storage)))
                    .collect();
                if offsets.len() >= 2 {
                    result.insert(region.start + index as u64 * 8, offsets);
                }
            }
        }
        result
    }
}

struct Queue {
    storage: u64,
    blocks: u64,
    front: u64,
    count: u64,
}

impl Queue {
    fn parse(bytes: &[u8], offset: usize) -> Option<Self> {
        let queue = Self {
            storage: word(bytes, offset)?,
            blocks: word(bytes, offset + 8)?,
            front: word(bytes, offset + 16)?,
            count: word(bytes, offset + 24)?,
        };
        (queue.storage != 0 && queue.blocks <= 1 << 20 && queue.blocks.is_power_of_two()
            && queue.front < 2 * queue.blocks && queue.count <= 2 * queue.blocks).then_some(queue)
    }
}

pub struct Collector {
    memory: ProcessMemory,
    readers: BTreeMap<u64, Vec<usize>>,
    observed: HashSet<[u8; 32]>,
    recent: VecDeque<[u8; 32]>,
    body: Vec<u8>,
    detected: u64,
    validated: u64,
    next_health: Instant,
    next_report: Instant,
}

impl Collector {
    pub fn open(process: &Path) -> io::Result<Self> {
        let memory = ProcessMemory::open(process)?;
        let readers = memory.locate();
        Ok(Self {
            memory, readers, observed: HashSet::new(), recent: VecDeque::new(), body: Vec::new(),
            detected: 0, validated: 0,
            next_health: Instant::now() + Duration::from_secs(1),
            next_report: Instant::now() + Duration::from_secs(15),
        })
    }

    pub fn reader_count(&self) -> usize {
        self.readers.len()
    }

    fn candidates(&self) -> (Vec<(u64, usize)>, bool) {
        let mut header = [0; CLIENT_SIZE];
        let mut bytes = [0; ENTRY_SIZE];
        let mut result = Vec::new();
        let mut active = false;
        for (&slot, offsets) in &self.readers {
            let address = self.memory.pointer(slot);
            let size = self.memory.read(address, &mut header);
            if let Some(next) = word(&header[..size], LINK_OFFSET as usize) {
                active |= next != 0 && next != address + LINK_OFFSET;
            }
            for &offset in offsets {
                let Some(queue) = Queue::parse(&header[..size], offset) else { continue };
                for index in queue.front..queue.front + queue.count.min(64) {
                    let slot = ((index / 2) & (queue.blocks - 1)) * 8;
                    let block = self.memory.pointer(queue.storage.saturating_add(slot));
                    if block == 0 {
                        continue;
                    }
                    let entry = self.memory.pointer(block.saturating_add((index % 2) * 8));
                    let size = self.memory.read(entry, &mut bytes);
                    for offset in (0..size.saturating_sub(15)).step_by(8) {
                        if bytes[offset + 15] != 255 {
                            continue;
                        }
                        let pointer = word(&bytes, offset).unwrap_or_default();
                        let length = (dword(&bytes, offset + 8).unwrap_or_default() & 0x0fff_ffff) as usize;
                        // Short strings, including request URLs, never become body candidates.
                        if (MIN_BODY..=MAX_BODY).contains(&length) && pointer != 0 && pointer % 8 == 0 {
                            result.push((pointer, length));
                        }
                    }
                }
            }
        }
        (result, active)
    }

    fn candidate(&mut self, address: u64, size: usize) -> Option<Snapshot> {
        let mut prefix = [0; 2];
        if self.memory.read(address, &mut prefix) != prefix.len() || &prefix != b"{\"" {
            return None;
        }
        self.body.resize(size, 0);
        if self.memory.read(address, &mut self.body) != size
            || self.body.iter().rev().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'}')
            || (memmem::find(&self.body, b"\"LastInventorySync\"").is_none()
                && memmem::find(&self.body, b"\"InventoryJson\"").is_none())
        {
            return None;
        }
        let digest: [u8; 32] = Sha256::digest(&self.body).into();
        if !self.observed.insert(digest) {
            return None;
        }
        self.recent.push_back(digest);
        if self.recent.len() > 128 {
            if let Some(expired) = self.recent.pop_front() {
                self.observed.remove(&expired);
            }
        }
        Snapshot::parse(&self.body)
    }

    /// Returns None when the process or deadline ends.
    pub fn next_batch(&mut self, deadline: Option<Instant>, diagnostics: bool) -> Option<Vec<Snapshot>> {
        while !stopped() {
            let now = Instant::now();
            if deadline.is_some_and(|deadline| now >= deadline) {
                break;
            }
            if now >= self.next_health {
                if !self.memory.alive() {
                    break;
                }
                self.next_health = now + Duration::from_secs(1);
            }
            let (candidates, active) = self.candidates();
            self.detected += candidates.len() as u64;
            let mut ready: Vec<_> = candidates.into_iter().filter_map(|(pointer, len)| self.candidate(pointer, len)).collect();
            self.validated += ready.len() as u64;
            if !ready.is_empty() {
                ready.sort_by(|left, right| left.revision.cmp(&right.revision));
                return Some(ready);
            }
            if !active {
                thread::sleep(Duration::from_millis(1));
            }
            if diagnostics && now >= self.next_report {
                eprintln!("Diagnóstico parcial: candidatos {}, documentos validados {}.", self.detected, self.validated);
                self.next_report = now + Duration::from_secs(15);
            }
        }
        if diagnostics {
            eprintln!("Diagnóstico da captura: candidatos {}, documentos validados {}.", self.detected, self.validated);
        }
        None
    }
}
