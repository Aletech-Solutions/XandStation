//! Local drive capacity/usage reporting for the Settings storage widget.

use serde::{Deserialize, Serialize};

/// Capacity/usage for a single local fixed drive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskUsageInfo {
    /// Drive root, e.g. `C:\` on Windows.
    pub path: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub used_percent: f32,
}

/// List every local fixed drive (excludes removable, network and optical
/// media) with its total/used/free capacity, for the Settings drive-usage
/// widget.
#[tauri::command]
pub async fn list_drive_usage() -> Result<Vec<DiskUsageInfo>, String> {
    tokio::task::spawn_blocking(list_fixed_drives)
        .await
        .map_err(|e| format!("disk usage task panicked: {e}"))
}

fn list_fixed_drives() -> Vec<DiskUsageInfo> {
    let mut out = Vec::new();
    for (path, total, available) in fixed_drive_capacities() {
        if total == 0 {
            continue;
        }
        let used = total.saturating_sub(available);
        let used_percent = (used as f64 / total as f64 * 100.0) as f32;
        out.push(DiskUsageInfo {
            path,
            total_bytes: total,
            available_bytes: available,
            used_bytes: used,
            used_percent,
        });
    }
    out
}

#[cfg(windows)]
fn fixed_drive_capacities() -> Vec<(String, u64, u64)> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
    };

    // `DRIVE_FIXED` = local hard disk (stable Win32 value).
    const DRIVE_FIXED: u32 = 3;

    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();

        let kind = unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) };
        if kind != DRIVE_FIXED {
            continue;
        }

        let mut available: u64 = 0;
        let mut total: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(wide.as_ptr()),
                Some(&mut available),
                Some(&mut total),
                None,
            )
        };
        if ok.is_ok() && total > 0 {
            out.push((root, total, available));
        }
    }
    out
}

#[cfg(not(windows))]
fn fixed_drive_capacities() -> Vec<(String, u64, u64)> {
    // XandStation targets Windows; no enumeration on other platforms.
    Vec::new()
}
