//! Windows Mobile hotspot: start it if needed and read its name and password, so one QR can join a phone to it and pair.
//! Elsewhere it returns an error (the pairing QR then simply has no Wi-Fi part).

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// True only while a hotspot that *we* switched on is running; one the user had already on is never touched.
static OURS: AtomicBool = AtomicBool::new(false);
/// Unix seconds of the last `credentials()` call: the pairing card asks again while it is open, which keeps the hotspot alive.
static TOUCHED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(windows)]
fn manager() -> Result<windows::Networking::NetworkOperators::NetworkOperatorTetheringManager, String> {
    use windows::Networking::{Connectivity::NetworkInformation, NetworkOperators::NetworkOperatorTetheringManager};
    let profile = NetworkInformation::GetInternetConnectionProfile().map_err(|_| "Connect this PC to a network first".to_string())?;
    NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile).map_err(|e| e.message())
}

#[cfg(windows)]
fn init() {
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok(); // already initialised is fine
}

/// Switch our hotspot off (no-op if we did not start it). Safe to call from any thread; waits for Windows.
#[cfg(windows)]
pub fn stop() {
    if OURS.swap(false, SeqCst) {
        let _ = std::thread::spawn(|| {
            init();
            if let Ok(m) = manager() {
                let _ = m.StopTetheringAsync().and_then(|o| o.get());
            }
        })
        .join();
    }
}

/// Turns our hotspot off once nobody is connected: 90 s after the last device leaves, or 5 min after it was last asked for if none joined.
#[cfg(windows)]
fn watch() {
    std::thread::spawn(|| {
        init();
        let (mut seen, mut idle) = (false, 0);
        while OURS.load(SeqCst) {
            std::thread::sleep(std::time::Duration::from_secs(15));
            match manager().and_then(|m| m.ClientCount().map_err(|e| e.message())) {
                Ok(0) => idle += (seen || now().saturating_sub(TOUCHED.load(SeqCst)) > 300) as u32,
                Ok(_) => (seen, idle) = (true, 0),
                Err(_) => {}
            }
            if idle >= 6 {
                stop();
            }
        }
    });
}

#[cfg(not(windows))]
pub fn stop() {}

/// (ssid, password) of this PC's hotspot, starting it when it is off. Blocks; call from a worker thread.
#[cfg(windows)]
pub fn credentials() -> Result<(String, String), String> {
    use windows::Networking::NetworkOperators::{TetheringOperationStatus, TetheringOperationalState, TetheringWiFiBand};
    let e = |e: windows::core::Error| e.message();
    init();
    TOUCHED.store(now(), SeqCst);
    let m = manager()?;
    if m.TetheringOperationalState().map_err(e)? != TetheringOperationalState::On {
        // 2.4 GHz is about half as fast; best effort, older Windows builds simply keep their band
        if let Ok(c) = m.GetCurrentAccessPointConfiguration()
            && c.IsBandSupported(TetheringWiFiBand::FiveGigahertz).unwrap_or(false)
            && c.SetBand(TetheringWiFiBand::FiveGigahertz).is_ok()
            && let Ok(op) = m.ConfigureAccessPointAsync(&c)
        {
            let _ = op.get();
        }
        let r = m.StartTetheringAsync().map_err(e)?.get().map_err(e)?;
        if r.Status().map_err(e)? != TetheringOperationStatus::Success {
            return Err(format!(
                "Windows could not start the hotspot ({:?}). Turn it on in Settings > Network > Mobile hotspot.",
                r.Status().ok()
            ));
        }
        if !OURS.swap(true, SeqCst) {
            watch();
        }
    }
    let c = m.GetCurrentAccessPointConfiguration().map_err(e)?;
    Ok((c.Ssid().map_err(e)?.to_string(), c.Passphrase().map_err(e)?.to_string()))
}

#[cfg(not(windows))]
pub fn credentials() -> Result<(String, String), String> {
    Err("Hotspot sharing is only available on Windows".into())
}
