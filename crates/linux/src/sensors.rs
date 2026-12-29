//! Readings from /proc and /sys. Nothing here needs root, except the processor's energy meter on most systems.
use minitoring_core::{
    config::Metrics,
    overlay::Readings,
    status::{Status, Why},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// (busy, total) in ticks since the start.
type Ticks = (u64, u64);
/// The energy meter of the processor. AMD processors have it under this name too.
const ENERGY: &str = "sys/class/powercap/intel-rapl:0/energy_uj";
const GPU_POWER: [&str; 2] = ["power1_average", "power1_input"];

pub struct Sensors {
    root: PathBuf,
    cpu_temp: Option<PathBuf>,
    cpu_energy: Option<PathBuf>,
    gpu: Option<Gpu>,
    ticks: Vec<Ticks>,
    ticks_time: f64,
    /// Load of the processor and of its busiest core, from the last time it was worked out.
    loads: (Option<f32>, Option<f32>),
    /// When the energy meter was read, and what it said in µJ.
    energy: Option<(f64, u64)>,
}
struct Gpu {
    dev: PathBuf,
    hwmon: Option<PathBuf>,
}

fn text(p: &Path) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}
fn number(p: &Path) -> Option<f64> {
    text(p)?.parse().ok()
}
fn dirs(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}

/// The first line is the whole processor, the rest are its cores.
fn parse_stat(s: &str) -> Vec<Ticks> {
    let line = |l: &str| {
        // user nice system idle iowait irq softirq steal; guest time is already inside user
        let v: Vec<u64> = l.split_whitespace().skip(1).take(8).filter_map(|n| n.parse().ok()).collect();
        let total: u64 = v.iter().sum();
        (total - v.iter().skip(3).take(2).sum::<u64>(), total)
    };
    s.lines().take_while(|l| l.starts_with("cpu")).map(line).collect()
}
fn load(old: Ticks, new: Ticks) -> Option<f32> {
    let total = new.1.checked_sub(old.1).filter(|t| *t > 0)?;
    Some((new.0.saturating_sub(old.0) as f32 * 100.0 / total as f32).min(100.0))
}
/// Memory in use, GB: everything that programs could not get.
fn parse_meminfo(s: &str) -> Option<f32> {
    let kb = |name: &str| s.lines().find_map(|l| l.strip_prefix(name)?.split_whitespace().next()?.parse::<f64>().ok());
    Some(((kb("MemTotal:")? - kb("MemAvailable:")?) / 1048576.0) as f32)
}

impl Sensors {
    /// `root` is "/", or a made-up tree in the tests.
    pub fn new(root: &Path, now: f64) -> Self {
        let hwmon = dirs(&root.join("sys/class/hwmon"));
        let chip = |names: &[&str]| hwmon.iter().find(|d| text(&d.join("name")).is_some_and(|n| names.contains(&n.as_str())));
        let cpu_temp = chip(&["k10temp", "zenpower", "coretemp"]).and_then(|d| {
            // some Ryzens add an offset to Tctl, and those have Tdie beside it
            let tdie = (1..4).find(|i| text(&d.join(format!("temp{i}_label"))).is_some_and(|l| l == "Tdie"));
            Some(d.join(format!("temp{}_input", tdie.unwrap_or(1)))).filter(|p| p.exists())
        });
        let energy = root.join(ENERGY);
        let gpu = dirs(&root.join("sys/class/drm"))
            .into_iter()
            .map(|d| d.join("device"))
            .filter(|d| d.join("gpu_busy_percent").exists())
            // the graphics inside the processor has little memory of its own
            .max_by_key(|d| number(&d.join("mem_info_vram_total")).unwrap_or(0.0) as u64)
            .map(|dev| Gpu { hwmon: dirs(&dev.join("hwmon")).into_iter().next(), dev });
        let mut s = Self {
            cpu_temp,
            cpu_energy: number(&energy).map(|_| energy),
            gpu,
            ticks: Vec::new(),
            ticks_time: now,
            loads: (None, None),
            energy: None,
            root: root.to_path_buf(),
        };
        s.ticks = s.read_ticks();
        s
    }
    /// What this computer doesn't tell, for the settings window to explain.
    pub fn status(&self) -> Status {
        let watts = |g: &Gpu| g.hwmon.as_ref().is_some_and(|h| GPU_POWER.iter().any(|n| h.join(n).exists()));
        Status {
            cpu_temp: self.cpu_temp.is_none().then_some(Why::Hardware),
            // the meter is often there, but only root may read it
            cpu_power: self.cpu_energy.is_none().then(|| if self.root.join(ENERGY).exists() { Why::Rights } else { Why::Hardware }),
            gpu: self.gpu.is_none().then_some(Why::Hardware),
            gpu_power: self.gpu.as_ref().filter(|g| !watts(g)).map(|_| Why::Hardware),
            ..Default::default()
        }
    }
    pub fn describe(&self) -> String {
        let has = |b: bool| if b { "yes" } else { "no" };
        let gpu = self.gpu.as_ref().map_or("none".into(), |g| g.dev.display().to_string());
        format!("cpu temperature: {}, cpu power: {}, gpu: {gpu}", has(self.cpu_temp.is_some()), has(self.cpu_energy.is_some()))
    }
    fn read_ticks(&self) -> Vec<Ticks> {
        text(&self.root.join("proc/stat")).map(|s| parse_stat(&s)).unwrap_or_default()
    }
    /// Reads only what `m` shows. `now` in seconds.
    pub fn read(&mut self, m: &Metrics, now: f64) -> Readings {
        let mut r = Readings::default();
        if m.load || m.core {
            // over a few milliseconds a core is either idle or at 100%, and that says nothing
            if now - self.ticks_time > 0.5 {
                let new = self.read_ticks();
                if new.len() == self.ticks.len() {
                    let mut loads = self.ticks.iter().zip(&new).map(|(a, b)| load(*a, *b));
                    self.loads = (loads.next().flatten(), loads.flatten().reduce(f32::max));
                }
                self.ticks = new;
                self.ticks_time = now;
            }
            (r.cpu.load, r.core) = self.loads;
        }
        if m.temp {
            r.cpu.temp = self.cpu_temp.as_deref().and_then(number).map(|v| (v / 1000.0) as f32);
        }
        if m.power {
            if let Some(uj) = self.cpu_energy.as_deref().and_then(number) {
                let new = (now, uj as u64);
                // the meter starts from zero now and then: skip that second
                if let Some((t, old)) = self.energy.replace(new).filter(|o| o.1 <= new.1 && now - o.0 > 0.1 && now - o.0 < 5.0) {
                    r.cpu.power = Some(((new.1 - old) as f64 / 1e6 / (now - t)) as f32);
                }
            }
        }
        if let Some(g) = &self.gpu {
            let hw = |names: &[&str]| g.hwmon.as_ref().and_then(|h| names.iter().find_map(|n| number(&h.join(n))));
            let dev = |name: &str| number(&g.dev.join(name));
            r.gpu.temp = m.temp.then(|| hw(&["temp1_input"])).flatten().map(|v| (v / 1000.0) as f32);
            r.gpu.power = m.power.then(|| hw(&GPU_POWER)).flatten().map(|v| (v / 1e6) as f32);
            r.gpu.load = m.load.then(|| dev("gpu_busy_percent")).flatten().map(|v| v as f32);
            r.clock = m.clock.then(|| hw(&["freq1_input"])).flatten().map(|v| (v / 1e6) as f32);
            r.vram = m.vram.then(|| dev("mem_info_vram_used")).flatten().map(|v| (v / 1073741824.0) as f32);
        }
        if m.ram {
            r.ram = text(&self.root.join("proc/meminfo")).and_then(|s| parse_meminfo(&s));
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: Metrics =
        Metrics { temp: true, load: true, power: true, core: true, clock: true, vram: true, ram: true, ..Metrics::NOTHING };

    #[test]
    fn a_whole_computer() {
        let root = std::env::temp_dir().join(format!("minitoring-sensors-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let put = |p: &str, s: &str| {
            let p = root.join(p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, s).unwrap();
        };
        put("proc/stat", "cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0\ncpu1 50 0 50 400 0 0 0 0\nintr 5\n");
        put("proc/meminfo", "MemTotal: 33554432 kB\nMemFree: 1 kB\nMemAvailable: 25165824 kB\n");
        put("sys/class/hwmon/hwmon0/name", "nvme\n");
        put("sys/class/hwmon/hwmon1/name", "k10temp\n");
        put("sys/class/hwmon/hwmon1/temp1_input", "58250\n");
        put("sys/class/powercap/intel-rapl:0/energy_uj", "1000000\n");
        for (card, vram) in [("card0", "536870912"), ("card1", "17095983104")] {
            put(&format!("sys/class/drm/{card}/device/mem_info_vram_total"), vram);
            put(&format!("sys/class/drm/{card}/device/gpu_busy_percent"), "7\n");
        }
        put("sys/class/drm/card1/device/gpu_busy_percent", "98\n");
        put("sys/class/drm/card1/device/mem_info_vram_used", "2147483648\n");
        put("sys/class/drm/card1/device/hwmon/hwmon6/temp1_input", "63000\n");
        put("sys/class/drm/card1/device/hwmon/hwmon6/power1_average", "220000000\n");
        put("sys/class/drm/card1/device/hwmon/hwmon6/freq1_input", "2970000000\n");
        let mut s = Sensors::new(&root, 9.0);
        assert_eq!(s.status(), Status::default(), "nothing is missing");
        s.read(&ALL, 10.0);
        put("proc/stat", "cpu  175 0 100 825 0 0 0 0 0 0\ncpu0 100 0 50 400 0 0 0 0\ncpu1 75 0 50 425 0 0 0 0\n");
        put("sys/class/powercap/intel-rapl:0/energy_uj", "131000000\n");
        let r = s.read(&ALL, 12.0);
        assert_eq!((r.cpu.load, r.core), (Some(75.0), Some(100.0)));
        assert_eq!((r.cpu.temp, r.cpu.power), (Some(58.25), Some(65.0)));
        assert_eq!((r.gpu.temp, r.gpu.load, r.gpu.power), (Some(63.0), Some(98.0), Some(220.0)));
        assert_eq!((r.clock, r.vram, r.ram), (Some(2970.0), Some(2.0), Some(8.0)));
        assert_eq!(s.read(&ALL, 12.1).core, Some(100.0)); // too soon for a new one
        assert_eq!(s.read(&Metrics::NOTHING, 13.0), Readings::default());
        // a meter that is there but can't be read, and a card that doesn't tell its watts
        put("sys/class/powercap/intel-rapl:0/energy_uj", "");
        fs::remove_file(root.join("sys/class/drm/card1/device/hwmon/hwmon6/power1_average")).unwrap();
        let missing = Status { cpu_power: Some(Why::Rights), gpu_power: Some(Why::Hardware), ..Default::default() };
        assert_eq!(Sensors::new(&root, 14.0).status(), missing);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn nothing_there() {
        let mut s = Sensors::new(Path::new("/nonexistent"), 0.0);
        assert_eq!(s.read(&ALL, 1.0), Readings::default());
        let nothing = Some(Why::Hardware);
        assert_eq!(s.status(), Status { cpu_temp: nothing, cpu_power: nothing, gpu: nothing, ..Default::default() });
    }
}
