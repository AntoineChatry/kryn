//! Load of the computer (step 4.5): processor, memory, graphics cards.
//! What cannot be measured is `None`, never zero.

use std::time::{Duration, Instant};

use serde::Serialize;
use sysinfo::{MemoryRefreshKind, System};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Load {
    /// Percent since the previous measure; `None` for the first one.
    pub cpu: Option<f32>,
    pub memory_used: Option<u64>,
    pub memory_total: Option<u64>,
    pub gpus: Vec<GpuLoad>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuLoad {
    pub name: String,
    /// Percent of the busiest engine since the previous measure, as in the Task Manager.
    pub usage: Option<f64>,
    /// Its own memory, not the part of the memory of the computer it may use.
    pub memory_used: Option<u64>,
    pub memory_total: u64,
}

/// Over less than this, a usage means nothing: the previous measure is given again.
const SHORTEST: Duration = Duration::from_millis(500);
/// Beyond this, a usage since the previous measure says nothing about now.
const STALE: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Monitor(Option<Running>);

struct Running {
    sys: System,
    #[cfg(windows)]
    gpus: gpu::Gpus,
    at: Instant,
    last: Option<Load>,
}

impl Monitor {
    /// Blocking, a few milliseconds.
    pub fn measure(&mut self) -> Load {
        self.0.take_if(|r| r.at.elapsed() > STALE);
        let running = self.0.get_or_insert_with(|| Running {
            sys: System::new(),
            #[cfg(windows)]
            gpus: gpu::Gpus::open(),
            at: Instant::now(),
            last: None,
        });
        if let Some(last) = running.last.as_ref().filter(|_| running.at.elapsed() < SHORTEST) {
            return last.clone();
        }
        running.at = Instant::now();
        let first = running.last.is_none();
        let sys = &mut running.sys;
        sys.refresh_cpu_usage();
        sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        let read = sys.total_memory() > 0;
        let load = Load {
            cpu: (!first && !sys.cpus().is_empty()).then(|| sys.global_cpu_usage()),
            memory_used: read.then(|| sys.used_memory()),
            memory_total: read.then(|| sys.total_memory()),
            #[cfg(windows)]
            gpus: running.gpus.measure(),
            #[cfg(not(windows))]
            gpus: Vec::new(),
        };
        running.last.insert(load).clone()
    }
}

/// Windows measures every card the same way, whatever its maker: no NVIDIA or AMD library.
#[cfg(windows)]
mod gpu {
    use std::collections::HashMap;

    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
    use windows::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
        PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
        PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    };
    use windows::core::{w, PCWSTR};

    use super::GpuLoad;

    /// `PDH_FMT_NOCAP100`, missing from the crate: values over 100 are not cut.
    const NO_CAP: u32 = 0x8000;

    struct Card {
        name: String,
        /// As written in the names of the counters.
        luid: String,
        memory: u64,
    }

    pub struct Gpus {
        cards: Vec<Card>,
        counters: Option<Counters>,
    }

    struct Counters {
        query: PDH_HQUERY,
        engines: Option<PDH_HCOUNTER>,
        memory: Option<PDH_HCOUNTER>,
    }

    // The handles are only used behind `&mut`, by one thread at a time.
    unsafe impl Send for Counters {}

    impl Drop for Counters {
        fn drop(&mut self) {
            unsafe { PdhCloseQuery(self.query) };
        }
    }

    impl Gpus {
        pub fn open() -> Self {
            let cards = cards().unwrap_or_default();
            Self { counters: if cards.is_empty() { None } else { Counters::open() }, cards }
        }

        pub fn measure(&mut self) -> Vec<GpuLoad> {
            let counters = self.counters.as_ref().filter(|c| unsafe { PdhCollectQueryData(c.query) } == 0);
            let engines = counters.and_then(|c| read(c.engines?));
            let memory = counters.and_then(|c| read(c.memory?));
            let load = |c: &Card| GpuLoad {
                name: c.name.clone(),
                usage: engines.as_deref().and_then(|e| busiest(e, &c.luid)),
                memory_used: memory.as_deref().and_then(|m| total(m, &c.luid)),
                memory_total: c.memory,
            };
            self.cards.iter().map(load).collect()
        }
    }

    impl Counters {
        fn open() -> Option<Self> {
            let mut query = PDH_HQUERY::default();
            if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
                return None;
            }
            let add = |path: PCWSTR| {
                let mut counter = PDH_HCOUNTER::default();
                (unsafe { PdhAddEnglishCounterW(query, path, 0, &mut counter) } == 0).then_some(counter)
            };
            Some(Self {
                engines: add(w!(r"\GPU Engine(*)\Utilization Percentage")),
                memory: add(w!(r"\GPU Adapter Memory(*)\Dedicated Usage")),
                query,
            })
        }
    }

    fn cards() -> windows::core::Result<Vec<Card>> {
        let mut out = Vec::new();
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            // Ends with an error after the last one.
            for i in 0.. {
                let Ok(adapter) = factory.EnumAdapters1(i) else { break };
                let d = adapter.GetDesc1()?;
                if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                    continue;
                }
                let end = d.Description.iter().position(|c| *c == 0).unwrap_or(d.Description.len());
                let luid = format!("luid_0x{:08x}_0x{:08x}_", d.AdapterLuid.HighPart, d.AdapterLuid.LowPart);
                // A card may be listed once per driver.
                if !out.iter().any(|c: &Card| c.luid == luid) {
                    out.push(Card {
                        name: String::from_utf16_lossy(&d.Description[..end]),
                        luid,
                        memory: d.DedicatedVideoMemory as u64,
                    });
                }
            }
        }
        Ok(out)
    }

    /// Value of each instance, names in lower case. `None`: nothing to read yet.
    fn read(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
        let format = PDH_FMT(PDH_FMT_DOUBLE.0 | NO_CAP);
        let (mut size, mut count) = (0, 0);
        if unsafe { PdhGetFormattedCounterArrayW(counter, format, &mut size, &mut count, None) } != PDH_MORE_DATA {
            return None;
        }
        // The names are written after the items: room for both, aligned for the items.
        let item = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let mut items = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); (size as usize).div_ceil(item)];
        if unsafe { PdhGetFormattedCounterArrayW(counter, format, &mut size, &mut count, Some(items.as_mut_ptr())) } != 0 {
            return None;
        }
        let valid = |i: &&PDH_FMT_COUNTERVALUE_ITEM_W| {
            [PDH_CSTATUS_VALID_DATA, PDH_CSTATUS_NEW_DATA].contains(&i.FmtValue.CStatus)
        };
        let value = |i: &PDH_FMT_COUNTERVALUE_ITEM_W| unsafe {
            Some((i.szName.to_string().ok()?.to_ascii_lowercase(), i.FmtValue.Anonymous.doubleValue))
        };
        Some(items[..count as usize].iter().filter(valid).filter_map(value).collect())
    }

    /// `pid_1_luid_0x0_0x1_phys_0_eng_3_engtype_3d`: each process has its part of an engine.
    fn busiest(values: &[(String, f64)], luid: &str) -> Option<f64> {
        let mut engines: HashMap<&str, f64> = HashMap::new();
        for (name, value) in values {
            if let Some(at) = name.find(luid) {
                *engines.entry(&name[at..]).or_default() += value;
            }
        }
        engines.into_values().reduce(f64::max).map(|v| v.min(100.0))
    }

    /// `luid_0x0_0x1_phys_0`
    fn total(values: &[(String, f64)], luid: &str) -> Option<u64> {
        values.iter().filter(|(n, _)| n.starts_with(luid)).map(|(_, v)| *v as u64).reduce(|a, b| a + b)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_busiest_engine_of_the_right_card_counts() {
            let v = |n: &str, x: f64| (n.to_owned(), x);
            let engines = [
                v("pid_1_luid_0x00000000_0x0000000a_phys_0_eng_0_engtype_3d", 20.0),
                v("pid_2_luid_0x00000000_0x0000000a_phys_0_eng_0_engtype_3d", 15.0),
                v("pid_2_luid_0x00000000_0x0000000a_phys_0_eng_5_engtype_compute 0", 30.0),
                v("pid_1_luid_0x00000000_0x0000000b_phys_0_eng_0_engtype_3d", 90.0),
            ];
            let luid = "luid_0x00000000_0x0000000a_";
            assert_eq!(busiest(&engines, luid), Some(35.0));
            assert_eq!(busiest(&engines, "luid_0x00000000_0x0000000c_"), None);
            let memory = [v("luid_0x00000000_0x0000000a_phys_0", 5.0), v("luid_0x00000000_0x0000000b_phys_0", 7.0)];
            assert_eq!(total(&memory, luid), Some(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_this_computer() {
        let mut m = Monitor::default();
        let first = m.measure();
        assert_eq!(first.cpu, None, "a usage needs two measures");
        assert_eq!(m.measure(), first, "too early");
        std::thread::sleep(SHORTEST);
        let load = m.measure();
        assert!((0.0..=100.0).contains(&load.cpu.unwrap()), "{load:?}");
        assert!(load.memory_used.unwrap() > 0 && load.memory_used < load.memory_total, "{load:?}");
        // The machine of the tests may have no graphics card.
        for g in &load.gpus {
            assert!(g.usage.is_none_or(|u| (0.0..=100.0).contains(&u)), "{g:?}");
        }
        println!("{load:#?}");
    }

    /// By hand, next to the Task Manager: cargo test -p kryn-core watch -- --ignored --nocapture
    #[test]
    #[ignore]
    fn watch() {
        let mut m = Monitor::default();
        for _ in 0..40 {
            let start = Instant::now();
            let l = m.measure();
            println!("{:?} in {:?}", l, start.elapsed());
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}
