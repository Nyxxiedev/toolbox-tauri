//! Internet speed test against Cloudflare's public speed-test endpoints.
//!
//! * latency: 6 GET requests to `/__down?bytes=0`; the reported latency is the
//!   **median** round-trip time (robust against a single slow sample) and
//!   jitter is the mean absolute difference between consecutive samples.
//! * download: GET `/__down?bytes=10000000` (10 MB), streamed in 64 KiB chunks.
//! * upload: POST 5,000,000 incompressible bytes to `/__up`.
//!
//! Throughput is decimal megabits per second: `bytes * 8 / 1_000_000 / seconds`.

use crate::Result;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::time::{Duration, Instant};

const LATENCY_URL: &str = "https://speed.cloudflare.com/__down?bytes=0";
const DOWNLOAD_URL: &str = "https://speed.cloudflare.com/__down?bytes=10000000";
const WARMUP_URL: &str = "https://speed.cloudflare.com/__down?bytes=1000000";
const UPLOAD_URL: &str = "https://speed.cloudflare.com/__up";
const LATENCY_SAMPLES: usize = 6;
const UPLOAD_BYTES: usize = 5_000_000;

/// Result of a speed test run.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct SpeedResult {
    pub download_mbps: f64,
    pub upload_mbps: f64,
    pub latency_ms: f64,
    pub jitter_ms: f64,
    pub server: String,
}

/// Convert a byte count and elapsed seconds into megabits per second.
pub fn compute_mbps(bytes: u64, seconds: f64) -> f64 {
    if bytes == 0 || !seconds.is_finite() || seconds <= 0.0 {
        return 0.0;
    }
    bytes as f64 * 8.0 / 1_000_000.0 / seconds
}

/// Median of a sample set (0.0 for an empty set).
pub fn median(samples: &[f64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let mut sorted: Vec<f64> = samples.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 0 {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    } else {
        sorted[mid]
    }
}

/// Mean absolute difference between consecutive samples (0.0 for < 2 samples).
pub fn mean_abs_diff(samples: &[f64]) -> f64 {
    if samples.len() < 2 {
        return 0.0;
    }
    let total: f64 = samples
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .sum();
    total / (samples.len() - 1) as f64
}

/// Deterministic incompressible-looking bytes (xorshift64) for the upload test.
pub fn generate_test_data(len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    while out.len() < len {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let bytes = state.to_le_bytes();
        let take = (len - out.len()).min(8);
        out.extend_from_slice(&bytes[..take]);
    }
    out
}

fn map_net_err(what: &str, e: ureq::Error) -> String {
    format!("Network error while {what} (Cloudflare speed test): {e}")
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent("toolbox-speedtest/1.0")
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .timeout_write(Duration::from_secs(30))
        .build()
}

/// Run latency, download and upload tests against Cloudflare.
pub fn run(progress: Option<&mut dyn FnMut(f64, &str)>) -> Result<SpeedResult> {
    let mut progress = progress;
    let agent = agent();

    // --- Latency: 6 tiny requests -------------------------------------
    let mut samples_ms: Vec<f64> = Vec::with_capacity(LATENCY_SAMPLES);
    for i in 0..LATENCY_SAMPLES {
        if let Some(cb) = progress.as_mut() {
            cb(
                0.02 + 0.16 * (i as f64 / LATENCY_SAMPLES as f64),
                &format!("Measuring latency ({}/{})...", i + 1, LATENCY_SAMPLES),
            );
        }
        let start = Instant::now();
        let resp = agent
            .get(LATENCY_URL)
            .timeout(Duration::from_secs(10))
            .call()
            .map_err(|e| map_net_err("measuring latency", e))?;
        let mut body = resp.into_reader();
        let mut sink = [0u8; 256];
        loop {
            match body.read(&mut sink) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) => {
                    return Err(format!(
                        "Network error while reading latency response (Cloudflare speed test): {e}"
                    )
                    .into())
                }
            }
        }
        samples_ms.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    let latency_ms = median(&samples_ms);
    let jitter_ms = mean_abs_diff(&samples_ms);

    // --- Warm-up (best effort, ignored on failure) ---------------------
    if let Some(cb) = progress.as_mut() {
        cb(0.2, "Warming up connection...");
    }
    if let Ok(resp) = agent.get(WARMUP_URL).timeout(Duration::from_secs(20)).call() {
        let mut r = resp.into_reader();
        let mut buf = [0u8; 65536];
        while let Ok(n) = r.read(&mut buf) {
            if n == 0 {
                break;
            }
        }
    }

    // --- Download: 10 MB ------------------------------------------------
    if let Some(cb) = progress.as_mut() {
        cb(0.2, "Testing download speed...");
    }
    let resp = agent
        .get(DOWNLOAD_URL)
        .timeout(Duration::from_secs(60))
        .call()
        .map_err(|e| map_net_err("testing download speed", e))?;
    let content_length = resp
        .header("Content-Length")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&n| n > 0);
    let mut reader = resp.into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let started = Instant::now();
    let mut total: u64 = 0;
    let mut last_bucket: i32 = -1;
    let mut read_err: Option<std::io::Error> = None;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                total += n as u64;
                let elapsed = started.elapsed().as_secs_f64().max(1e-6);
                let frac = match content_length {
                    Some(len) => (total as f64 / len as f64).clamp(0.0, 1.0),
                    // Unknown length: assume ~10 Mbps finishes in a few seconds.
                    None => (elapsed / 6.0).clamp(0.0, 0.98),
                };
                let bucket = (frac * 100.0) as i32;
                if bucket != last_bucket && bucket % 2 == 0 {
                    last_bucket = bucket;
                    if let Some(cb) = progress.as_mut() {
                        let mbps = compute_mbps(total, elapsed);
                        cb(
                            0.2 + 0.4 * frac,
                            &format!("Downloading... {:.1} Mbps", mbps),
                        );
                    }
                }
            }
            Err(e) => {
                read_err = Some(e);
                break;
            }
        }
    }
    if let Some(e) = read_err {
        return Err(
            format!("Network error while reading download data (Cloudflare speed test): {e}")
                .into(),
        );
    }
    let download_secs = started.elapsed().as_secs_f64();
    let download_mbps = compute_mbps(total, download_secs);

    // --- Upload: 5 MB ---------------------------------------------------
    if let Some(cb) = progress.as_mut() {
        cb(0.6, "Testing upload speed...");
    }
    let data = generate_test_data(UPLOAD_BYTES);
    let started = Instant::now();
    let resp = agent
        .post(UPLOAD_URL)
        .set("Content-Type", "application/octet-stream")
        .timeout(Duration::from_secs(60))
        .send_bytes(&data)
        .map_err(|e| map_net_err("testing upload speed", e))?;
    // Drain the (small) response body so the upload is fully acknowledged.
    let _ = resp.into_string();
    let upload_secs = started.elapsed().as_secs_f64();
    let upload_mbps = compute_mbps(data.len() as u64, upload_secs);
    if let Some(cb) = progress.as_mut() {
        cb(0.98, "Finishing...");
    }

    // `latency_ms` is the median, `jitter_ms` the mean absolute difference.
    if let Some(cb) = progress.as_mut() {
        cb(1.0, "Done");
    }
    Ok(SpeedResult {
        download_mbps,
        upload_mbps,
        latency_ms,
        jitter_ms,
        server: "Cloudflare".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mbps_conversion() {
        // 10 MB in 1 second = 80 Mbps (decimal megabits).
        assert!((compute_mbps(10_000_000, 1.0) - 80.0).abs() < 1e-9);
        assert!((compute_mbps(5_000_000, 0.5) - 80.0).abs() < 1e-9);
        assert_eq!(compute_mbps(0, 1.0), 0.0);
        assert_eq!(compute_mbps(1000, 0.0), 0.0);
        assert_eq!(compute_mbps(1000, -1.0), 0.0);
        assert_eq!(compute_mbps(1000, f64::NAN), 0.0);
    }

    #[test]
    fn median_is_robust() {
        assert_eq!(median(&[]), 0.0);
        assert_eq!(median(&[5.0]), 5.0);
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[1.0, 2.0, 3.0, 4.0]), 2.5);
        assert_eq!(median(&[100.0, 1.0, 2.0, 3.0, 4.0]), 3.0);
    }

    #[test]
    fn jitter_mean_abs_difference() {
        assert_eq!(mean_abs_diff(&[]), 0.0);
        assert_eq!(mean_abs_diff(&[5.0]), 0.0);
        // |2-1| + |4-2| = 3 over 2 diffs = 1.5
        assert!((mean_abs_diff(&[1.0, 2.0, 4.0]) - 1.5).abs() < 1e-9);
        assert_eq!(mean_abs_diff(&[3.0, 3.0, 3.0]), 0.0);
    }

    #[test]
    fn generated_data_is_exact_length_and_not_constant() {
        let data = generate_test_data(UPLOAD_BYTES);
        assert_eq!(data.len(), UPLOAD_BYTES);
        assert!(data.windows(2).any(|w| w[0] != w[1]));
        let all_same = data.iter().all(|&b| b == data[0]);
        assert!(!all_same);
        let small = generate_test_data(3);
        assert_eq!(small.len(), 3);
        // Deterministic across calls.
        assert_eq!(generate_test_data(64), generate_test_data(64));
        // Byte distribution is not trivially dominated by one value.
        let zeros = data.iter().filter(|&&b| b == 0).count();
        assert!(zeros < UPLOAD_BYTES / 100);
    }

    #[test]
    fn default_result_is_serialisable() {
        let r = SpeedResult::default();
        assert_eq!(r.server, "");
        let json = serde_json::to_string(&r).unwrap();
        assert!(json.contains("download_mbps"));
        let back: SpeedResult = serde_json::from_str(&json).unwrap();
        assert_eq!(back.download_mbps, 0.0);
    }

    /// Live network test — run explicitly with:
    /// `cargo test -p toolbox-core -- --ignored speedtest`
    #[test]
    #[ignore]
    fn speedtest_live_cloudflare() {
        let mut updates = 0usize;
        let result = run(Some(&mut |_f, _m| updates += 1)).expect("live speed test failed");
        assert_eq!(result.server, "Cloudflare");
        assert!(result.download_mbps > 0.0);
        assert!(result.upload_mbps > 0.0);
        assert!(result.latency_ms > 0.0);
        assert!(result.jitter_ms >= 0.0);
        assert!(updates > 0);
    }
}
