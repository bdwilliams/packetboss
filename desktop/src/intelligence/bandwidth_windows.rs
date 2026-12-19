//! Native IP Helper adapter counters + an independently owned kernel-network ETW session.

use super::{
    decode_transfer, mbps, AdapterCounters, BandwidthSnapshot, ProcessBandwidth, RateBaseline,
};
use std::collections::BTreeMap;
use std::mem::{size_of, zeroed};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetBestInterfaceEx, GetIfEntry2, MIB_IF_ROW2,
};
use windows_sys::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6,
};
use windows_sys::Win32::System::Diagnostics::Etw::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

const TCP: GUID = GUID::from_u128(0x9a280ac0_c8e0_11d1_84e2_00c04fb998a2);
const UDP: GUID = GUID::from_u128(0xbf3a50c5_a9c9_4988_a005_2df0b7c80f80);
const INTERVAL: Duration = Duration::from_secs(2);

#[derive(Default)]
struct WorkerState {
    stop: bool,
    latest: Option<(Instant, BandwidthSnapshot)>,
}

pub(super) struct Collector {
    state: Arc<(Mutex<WorkerState>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl Collector {
    pub fn start() -> Self {
        let state = Arc::new((Mutex::new(WorkerState::default()), Condvar::new()));
        let worker_state = Arc::clone(&state);
        let worker = thread::spawn(move || run(worker_state));
        Self {
            state,
            worker: Some(worker),
        }
    }

    pub fn snapshot(&self) -> Option<(Instant, BandwidthSnapshot)> {
        self.state.0.lock().ok()?.latest.clone()
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.0.lock() {
            state.stop = true;
        }
        self.state.1.notify_all();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn run(shared: Arc<(Mutex<WorkerState>, Condvar)>) {
    let mut baseline = RateBaseline::default();
    let mut session: Option<NetworkSession> = None;
    let mut last_attempt = Instant::now() - Duration::from_secs(31);
    let mut attribution_error = "Collecting TCP/UDP events.".to_owned();
    loop {
        let time = Instant::now();
        if session.is_none() && last_attempt.elapsed() >= Duration::from_secs(30) {
            last_attempt = time;
            match NetworkSession::start() {
                Ok(started) => session = Some(started),
                Err(error) => attribution_error = error,
            }
        }
        let mut snap = BandwidthSnapshot::default();
        match adapter_counters() {
            Ok((counters, adapter)) => {
                snap.adapter = Some(adapter);
                if let Some((down, up)) = baseline.update(counters) {
                    snap.total_download_mbps = Some(down);
                    snap.total_upload_mbps = Some(up);
                    snap.supported = true;
                } else {
                    snap.unavailable_reason = Some("Collecting adapter baseline after startup, route change, or counter reset.".into());
                }
            }
            Err(error) => {
                baseline = RateBaseline::default();
                snap.unavailable_reason = Some(error);
            }
        }
        if let Some(trace) = &mut session {
            match trace.take_rates() {
                Ok(rows) => {
                    snap.attribution_available = true;
                    snap.processes = rows;
                }
                Err(error) => {
                    attribution_error = error.clone();
                    snap.attribution_reason = Some(error);
                    if trace.consumer.as_ref().is_some_and(JoinHandle::is_finished) {
                        session = None;
                        last_attempt = time;
                    }
                }
            }
        } else {
            snap.attribution_reason = Some(attribution_error.clone());
        }
        let (lock, wake) = &*shared;
        let Ok(mut state) = lock.lock() else {
            return;
        };
        state.latest = Some((Instant::now(), snap));
        if state.stop {
            break;
        }
        let Ok((state, _)) = wake.wait_timeout_while(state, INTERVAL, |state| !state.stop) else {
            return;
        };
        if state.stop {
            break;
        }
    }
}

fn adapter_counters() -> Result<(AdapterCounters, String), String> {
    let mut destination: SOCKADDR_IN = unsafe { zeroed() };
    destination.sin_family = AF_INET;
    destination.sin_addr.S_un.S_addr = u32::from_ne_bytes([1, 1, 1, 1]);
    let mut index = 0;
    let code =
        unsafe { GetBestInterfaceEx(&destination as *const _ as *const SOCKADDR, &mut index) };
    let route = if code == 0 {
        "1.1.1.1"
    } else {
        let mut ipv6: SOCKADDR_IN6 = unsafe { zeroed() };
        ipv6.sin6_family = AF_INET6;
        ipv6.sin6_addr.u.Byte = [
            0x26, 0x06, 0x47, 0, 0x47, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x11, 0x11,
        ];
        let code = unsafe { GetBestInterfaceEx(&ipv6 as *const _ as *const SOCKADDR, &mut index) };
        if code != 0 {
            return Err(format!(
                "No public-probe adapter route (Windows error {code})."
            ));
        }
        "2606:4700:4700::1111"
    };
    let mut row: MIB_IF_ROW2 = unsafe { zeroed() };
    row.InterfaceIndex = index;
    let code = unsafe { GetIfEntry2(&mut row) };
    if code != 0 {
        return Err(format!(
            "Adapter counters unavailable (Windows error {code})."
        ));
    }
    if row.OperStatus != 1 || row.Type == 24 {
        return Err("The selected adapter is down or loopback.".into());
    }
    let end = row
        .Alias
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(row.Alias.len());
    let name = String::from_utf16_lossy(&row.Alias[..end]);
    Ok((
        AdapterCounters {
            id: unsafe { row.InterfaceLuid.Value },
            received: row.InOctets,
            sent: row.OutOctets,
            time: Instant::now(),
        },
        format!("{name} · route to {route}"),
    ))
}

#[derive(Default)]
struct Events {
    bytes: BTreeMap<u32, (u64, u64)>,
    seen: bool,
    overflow: bool,
}

#[repr(C)]
struct Properties {
    trace: EVENT_TRACE_PROPERTIES,
    name: [u16; 128],
}

impl Properties {
    fn new(name: &[u16]) -> Box<Self> {
        let mut value: Box<Self> = Box::new(unsafe { zeroed() });
        value.trace.Wnode.BufferSize = size_of::<Self>() as u32;
        value.trace.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        value.trace.Wnode.ClientContext = 1;
        value.trace.LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
        value.name[..name.len()].copy_from_slice(name);
        value
    }
}

struct NetworkSession {
    handle: CONTROLTRACE_HANDLE,
    trace: PROCESSTRACE_HANDLE,
    properties: Box<Properties>,
    events: Arc<Mutex<Events>>,
    consumer: Option<JoinHandle<u32>>,
    lost: u32,
    last_drain: Instant,
    window_start: u64,
}

impl NetworkSession {
    fn start() -> Result<Self, String> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
        let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name: Vec<u16> = format!("PacketBoss-Bandwidth-{}-{serial}", std::process::id())
            .encode_utf16()
            .chain([0])
            .collect();
        let mut properties = Properties::new(&name);
        properties.trace.Wnode.Guid = GUID::from_u128(
            0x11d3bf10_abc1_4c20_9912_000000000000
                | ((std::process::id() as u128) << 16)
                | serial as u128,
        );
        properties.trace.BufferSize = 64;
        properties.trace.MinimumBuffers = 16;
        properties.trace.MaximumBuffers = 128;
        properties.trace.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_SYSTEM_LOGGER_MODE;
        properties.trace.FlushTimer = 1;
        properties.trace.EnableFlags =
            EVENT_TRACE_FLAG_NETWORK_TCPIP | EVENT_TRACE_FLAG_NO_SYSCONFIG;
        let mut handle = CONTROLTRACE_HANDLE { Value: 0 };
        let code = unsafe { StartTraceW(&mut handle, name.as_ptr(), &mut properties.trace) };
        if code != 0 {
            return Err(format!("Per-app ETW capture unavailable (Windows error {code}). Run PacketBoss as administrator; adapter totals can still work. Retrying in 30 s."));
        }
        let events = Arc::new(Mutex::new(Events::default()));
        let mut logfile: EVENT_TRACE_LOGFILEW = unsafe { zeroed() };
        logfile.LoggerName = name.as_ptr() as *mut u16;
        logfile.Anonymous1.ProcessTraceMode =
            PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        logfile.Anonymous2.EventRecordCallback = Some(on_event);
        logfile.Context = Arc::as_ptr(&events) as *mut std::ffi::c_void;
        let trace = unsafe { OpenTraceW(&mut logfile) };
        if trace.Value == u64::MAX {
            unsafe {
                ControlTraceW(
                    handle,
                    std::ptr::null(),
                    &mut properties.trace,
                    EVENT_TRACE_CONTROL_STOP,
                );
            }
            return Err("Cannot open the per-app ETW consumer.".into());
        }
        let keep_alive = Arc::clone(&events);
        let consumer = thread::spawn(move || {
            let _events = keep_alive;
            unsafe { ProcessTrace(&trace, 1, std::ptr::null(), std::ptr::null()) }
        });
        Ok(Self {
            handle,
            trace,
            properties,
            events,
            consumer: Some(consumer),
            lost: 0,
            last_drain: Instant::now(),
            window_start: wall_clock_filetime(),
        })
    }

    fn take_rates(&mut self) -> Result<Vec<ProcessBandwidth>, String> {
        if self.consumer.as_ref().is_some_and(JoinHandle::is_finished) {
            return Err(
                "Per-app ETW consumer stopped; attribution unavailable until restart.".into(),
            );
        }
        let code = unsafe {
            ControlTraceW(
                self.handle,
                std::ptr::null(),
                &mut self.properties.trace,
                EVENT_TRACE_CONTROL_QUERY,
            )
        };
        let mut events = self
            .events
            .lock()
            .map_err(|_| "Per-app event counters unavailable.")?;
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_drain).as_secs_f64();
        self.last_drain = now;
        let window_start = self.window_start;
        self.window_start = wall_clock_filetime();
        let bytes = std::mem::take(&mut events.bytes);
        let overflow = std::mem::take(&mut events.overflow);
        let lost = self
            .properties
            .trace
            .EventsLost
            .saturating_add(self.properties.trace.RealTimeBuffersLost);
        let lost_events = lost != self.lost;
        self.lost = lost;
        if code != 0 || lost_events || overflow {
            return Err(format!("Incomplete per-app sample (ETW status {code}, lost events/buffers {lost}); rates withheld."));
        }
        if !events.seen || !(0.1..=6.0).contains(&elapsed) {
            return Err("Waiting for attributable TCP/UDP traffic.".into());
        }
        drop(events);
        let names = process_names(window_start);
        let mut rows: Vec<_> = bytes
            .into_iter()
            .map(|(pid, (received, sent))| ProcessBandwidth {
                name: names
                    .get(&pid)
                    .cloned()
                    .unwrap_or_else(|| format!("PID {pid} (name unavailable)")),
                pid,
                download_mbps: mbps(received, elapsed),
                upload_mbps: mbps(sent, elapsed),
                is_game: false,
            })
            .collect();
        rows.sort_by(|a, b| {
            (b.download_mbps + b.upload_mbps)
                .total_cmp(&(a.download_mbps + a.upload_mbps))
                .then(a.pid.cmp(&b.pid))
        });
        rows.truncate(32);
        Ok(rows)
    }
}

impl Drop for NetworkSession {
    fn drop(&mut self) {
        unsafe {
            ControlTraceW(
                self.handle,
                std::ptr::null(),
                &mut self.properties.trace,
                EVENT_TRACE_CONTROL_STOP,
            );
            CloseTrace(self.trace);
        }
        if let Some(consumer) = self.consumer.take() {
            let _ = consumer.join();
        }
    }
}

unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    let Some(record) = record.as_ref() else {
        return;
    };
    if record.UserContext.is_null() || record.UserData.is_null() {
        return;
    }
    let guid = &record.EventHeader.ProviderId;
    if !(same_guid(guid, &TCP) || same_guid(guid, &UDP)) {
        return;
    }
    let data =
        std::slice::from_raw_parts(record.UserData as *const u8, record.UserDataLength as usize);
    let Some(transfer) = decode_transfer(
        record.EventHeader.EventDescriptor.Opcode,
        record.EventHeader.EventDescriptor.Version,
        data,
    ) else {
        return;
    };
    let events = &*(record.UserContext as *const Mutex<Events>);
    let Ok(mut events) = events.lock() else {
        return;
    };
    events.seen = true;
    if events.bytes.len() >= 4096 && !events.bytes.contains_key(&transfer.pid) {
        events.overflow = true;
        return;
    }
    let counters = events.bytes.entry(transfer.pid).or_default();
    counters.0 = counters.0.saturating_add(transfer.received);
    counters.1 = counters.1.saturating_add(transfer.sent);
}

fn same_guid(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

fn process_names(window_start: u64) -> BTreeMap<u32, String> {
    let mut names = BTreeMap::new();
    unsafe {
        let handle = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if handle == INVALID_HANDLE_VALUE {
            return names;
        }
        let mut entry: PROCESSENTRY32W = zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(handle, &mut entry) != 0 {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|unit| *unit == 0)
                    .unwrap_or(entry.szExeFile.len());
                let process =
                    OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
                if !process.is_null() {
                    let mut created: FILETIME = zeroed();
                    let mut exited = zeroed();
                    let mut kernel = zeroed();
                    let mut user = zeroed();
                    let ok =
                        GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user)
                            != 0;
                    CloseHandle(process);
                    // A PID reused or first created within this window cannot safely name all its bytes.
                    let creation =
                        ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64;
                    if ok && creation <= window_start {
                        names.insert(
                            entry.th32ProcessID,
                            String::from_utf16_lossy(&entry.szExeFile[..end]),
                        );
                    }
                }
                if Process32NextW(handle, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(handle);
    }
    names
}

fn wall_clock_filetime() -> u64 {
    let mut time: FILETIME = unsafe { zeroed() };
    unsafe {
        GetSystemTimeAsFileTime(&mut time);
    }
    ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevated_session_is_private_and_is_removed_on_drop() {
        if !crate::packet_monitor::elevated() {
            return;
        }
        let mut session = NetworkSession::start().expect("start a private kernel-network session");
        let name = session.properties.name;
        let code = unsafe {
            ControlTraceW(
                session.handle,
                std::ptr::null(),
                &mut session.properties.trace,
                EVENT_TRACE_CONTROL_QUERY,
            )
        };
        assert_eq!(code, 0);
        drop(session);
        let mut properties = Properties::new(&name);
        let code = unsafe {
            ControlTraceW(
                CONTROLTRACE_HANDLE { Value: 0 },
                name.as_ptr(),
                &mut properties.trace,
                EVENT_TRACE_CONTROL_QUERY,
            )
        };
        assert_eq!(code, 4201, "the PacketBoss-owned session must be gone");
    }
}
