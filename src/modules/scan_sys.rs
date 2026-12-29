use colored::*;
use machine_info::Machine;
use memory_stats::memory_stats;
use serde::{Deserialize, Serialize};
use serde_json::{self};
use std::fs;
use std::{collections::HashMap, thread::sleep, time::Duration};
use sysinfo::System;

#[derive(Deserialize, Debug, Serialize, Default)]
pub struct Sysinfo {
    // pub name_user:String,
    pub name_os: String,
    pub os_vertion: String,
    pub kernel: String,
    pub hostname: String,
    pub memory_size_as_mb: u64,
    pub cpu_brand: String,
    pub physical_cores: u32,
    pub total_processor: u32,
    pub hyperthreading_enabled: bool,
    pub gpu: String,
    pub gpu_brand: String,
    pub gpu_memory_as_mb: u64,
    pub gpu_temperatuer_celsius: u32,
}

// impl Default for Sysinfo {
//     fn default() -> Self {
//         Sysinfo {
//             // name_user:String::new(),
//             os_vertion: String::new(),
//             name_os: String::new(),
//             hostname: String::new(),
//             gpu: String::new(),
//             gpu_brand: String::new(),
//             cpu_brand: String::new(),
//             kernel: String::new(),
//             memory_size_as_mb: 0,
//             total_processor: 0,
//             physical_cores: 0,
//             hyperthreading_enabled: false,
//             gpu_memory_as_mb: 0,
//             gpu_temperatuer_celsius: 0,
//         }
//     }
// }

const BYTES_PER_MEBIBYTE: u64 = 1024 * 1024;

fn bytes_to_mib(bytes: u64) -> u64 {
    bytes / BYTES_PER_MEBIBYTE
}

fn average_gpu_temperature(temperatures: impl IntoIterator<Item = u32>) -> u32 {
    let (sum, count) =
        temperatures
            .into_iter()
            .fold((0_u64, 0_u64), |(sum, count), temperature| {
                (
                    sum.saturating_add(u64::from(temperature)),
                    count.saturating_add(1),
                )
            });

    if count == 0 {
        0
    } else {
        (sum / count).min(u64::from(u32::MAX)) as u32
    }
}

impl Sysinfo {
    pub fn auto_fill(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        //auto fill System info
        let sys_info = Machine::new().system_info();
        self.name_os = sys_info.os_name;
        self.cpu_brand = sys_info.processor.brand;
        self.hostname = sys_info.hostname;
        self.kernel = sys_info.kernel_version;
        self.memory_size_as_mb = bytes_to_mib(sys_info.memory);
        self.gpu = sys_info.graphics.iter().map(|m| m.name.clone()).collect();
        self.gpu_memory_as_mb = sys_info
            .graphics
            .iter()
            .map(|gpu| bytes_to_mib(gpu.memory))
            .fold(0_u64, u64::saturating_add);
        self.gpu_temperatuer_celsius =
            average_gpu_temperature(sys_info.graphics.iter().map(|gpu| gpu.temperature));
        self.gpu_brand = sys_info.graphics.iter().map(|g| g.brand.clone()).collect();
        self.os_vertion = sys_info.os_version;
        self.total_processor = Cpuinfo::get_thread_core();
        self.physical_cores = Cpuinfo::get_core();
        self.hyperthreading_enabled = self.total_processor > self.physical_cores;

        //self.name_user = sys_info.distribution;

        //Save data in json
        // let _ = self.save_to_json("SystemIndo.json");
        Ok(())
    }
    #[allow(dead_code)]
    pub fn save_to_json(&self, filename: &str) -> Result<(), Box<dyn std::error::Error>> {
        let json = serde_json::to_string_pretty(self)?;
        fs::write(filename, json)?;
        Ok(())
    }
    #[allow(dead_code)]
    pub fn display(&self) {
        let field_map: HashMap<&str, String> = HashMap::from([
            ("name_os", self.name_os.clone()),
            ("kernel", self.kernel.clone()),
            ("hostname", self.hostname.clone()),
            ("memory_size_as_mb", self.memory_size_as_mb.to_string()),
            ("cpu_brand", self.cpu_brand.clone()),
            ("gpu", self.gpu.clone()),
            ("gpu_brand", self.gpu_brand.clone()),
            ("gpu_memory_as_mb", self.gpu_memory_as_mb.to_string()),
            (
                "gpu_temperatuer_celsius",
                self.gpu_temperatuer_celsius.to_string(),
            ),
        ]);

        let field_names = vec![
            "name_os",
            "kernel",
            "hostname",
            "memory_size_as_mb",
            "cpu_brand",
            "gpu",
            "gpu_brand",
            "gpu_memory_as_mb",
            "gpu_temperatuer_celsius",
        ];

        field_names
            .iter()
            .filter_map(|name| field_map.get(name).map(|value| (name, value)))
            .for_each(|(name, value)| println!("{}: {}", name.blue().bold(), value.green()));
    }
    pub fn data_vec(&self) -> Vec<(String, String)> {
        let data = vec![
            ("OS".to_string(), self.name_os.clone()),
            ("kernel".to_string(), self.kernel.clone()),
            ("hostname".to_string(), self.hostname.clone()),
            (
                "memory".to_string(),
                format!("{:.2}GB", self.memory_size_as_mb as f32 / 1000.0).to_string(),
            ),
            ("CPU".to_string(), self.cpu_brand.clone()),
            ("GPU".to_string(), self.gpu.clone()),
            ("GPU brand".to_string(), self.gpu_brand.clone()),
            (
                "GPU memory".to_string(),
                format!("{:.2}GB", self.gpu_memory_as_mb as f32 / 1000.0).to_string(),
            ),
            (
                "GPU temperature".to_string(),
                format!("{}C", self.gpu_temperatuer_celsius.clone()),
            ),
        ];
        data
    }
}

//get CPU usage
#[derive(Debug, Default)]
pub struct Cpuinfo {
    sys: System,
}
impl Cpuinfo {
    #[allow(dead_code)]
    pub fn get_cpu_usage(&mut self) -> f32 {
        self.sys.refresh_cpu_usage();

        sleep(Duration::from_millis(200));
        self.sys.global_cpu_usage()
    }
    pub fn get_core() -> u32 {
        let physical_core = sysinfo::System::physical_core_count();
        match physical_core {
            Some(count) => count as u32,
            None => todo!(),
        }
    }
    pub fn get_thread_core() -> u32 {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        sys.cpus().len() as u32
    }
}

#[allow(dead_code)]
pub fn physical_mem_stats() -> Option<f64> {
    memory_stats().map(|usage| (usage.physical_mem as f32 / 1024.0).into())
}

#[allow(dead_code)]
pub fn virtual_mem_stats() -> Option<f64> {
    memory_stats().map(|usage| (usage.virtual_mem as f32 / 1024.0).into())
}
#[allow(dead_code)]
pub fn total_mem_stats(phy: f64, vir: f64) -> Option<f64> {
    let total = phy + vir;
    Some(total)
}

#[cfg(test)]
#[path = "../../tests/unit/system_info_conversions.rs"]
mod conversion_tests;
