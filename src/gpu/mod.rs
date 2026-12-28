//! GPU drawing: the 360 view (on screen) and the offscreen renderer (export).

pub(crate) mod mips;
pub(crate) mod projection;
mod cuda;
pub(crate) mod direct;
pub(crate) mod intake;
pub(crate) mod render;
pub(crate) mod seam_strips;
pub(crate) mod sight;
pub(crate) mod view360;
pub(crate) mod zoom;

use std::time::Duration;

use eframe::egui_wgpu::wgpu;

use crate::media::stuck;
use crate::tr;

/// How long drawing may take before the graphics card is taken for stuck. No limit where the CPU
/// draws in its place: that one is only slow.
pub(crate) fn time_limit(device: &wgpu::Device) -> Option<Duration> {
    (device.adapter_info().device_type != wgpu::DeviceType::Cpu).then_some(stuck::LIMIT)
}

/// Waits until the graphics card has done the work up to `submission` (`None` = all of it).
/// An error means that it does not answer.
pub(crate) fn wait(device: &wgpu::Device, submission: Option<wgpu::SubmissionIndex>) -> Result<(), String> {
    match device.poll(wgpu::PollType::Wait { submission_index: submission, timeout: time_limit(device) }) {
        Ok(_) => Ok(()),
        Err(e) => {
            eprintln!("the graphics card does not finish drawing: {e}");
            stuck::drawing_stopped();
            Err(tr!("error-gpu-drawing-stuck"))
        }
    }
}
