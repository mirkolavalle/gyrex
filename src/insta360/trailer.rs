//! Insta360 trailer at the end of `.insv` files: records read backwards, among them the camera and
//! its settings (`0x101`) and the IMU (`0x300`).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use crate::tr;

const MAGIC: &[u8; 32] = b"8db42d694ccc418790edff439fe026bf";
/// Fixed tail: 32 zero bytes, u32 size, u32 version, magic.
const FIXED_TAIL: usize = 32 + 4 + 4 + 32;

pub const ID_INFO: u16 = 0x101;
pub const ID_THUMBNAIL: u16 = 0x200;
pub const ID_IMU: u16 = 0x300;
/// When each frame was taken and for how long it was exposed.
pub const ID_FRAMES: u16 = 0x400;

/// The camera that recorded the file (info record: protobuf with field 1 = serial number,
/// 2 = model, 3 = firmware).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Camera {
    pub serial: String,
    pub model: String,
    pub firmware: String,
}

/// How the video is cut from the sensor (info record, field 27): each lens has a square
/// `lens`×`lens` of the sensor, of which the central `used`×`used` goes into the video
/// (X2: 3040 → 2880, X3: 5952 → 5760, X5: 5376 → 5312).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SensorCrop {
    pub lens: [u32; 2],
    pub used: [u32; 2],
}

/// The trailer of a file, with the records still to be interpreted.
pub struct Trailer {
    #[allow(dead_code)] // informational only, for now
    pub version: u32,
    /// (id, content) in the order in which they appear in the file.
    pub records: Vec<(u16, Vec<u8>)>,
}

/// Format of the IMU record (`0x300`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImuFormat {
    /// ONE X2: 56-byte entries, u64 milliseconds + 3 × f64 accelerometer (g) + 3 × f64 gyroscope
    /// (rad/s), 500 Hz.
    Full,
    /// X3, X5: 20-byte entries, u64 microseconds + 6 × u16 with zero at 32768 (accelerometer then
    /// gyroscope, integers), 1000 Hz. The full scales are in the info record (`ImuRange`), the
    /// axes were measured on the X5.
    Compact,
}

/// Full scale of the integers of the compact format (info record, field 65): what 32768 means.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ImuRange {
    acc_g: f64,
    gyro_deg_s: f64,
}

/// The range in every file seen (X3, X5), for files that do not say it.
const DEFAULT_IMU_RANGE: ImuRange = ImuRange { acc_g: 32.0, gyro_deg_s: 2000.0 };

/// One IMU reading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImuSample {
    /// Milliseconds, camera clock.
    pub ms: f64,
    /// Acceleration in g.
    pub acc: [f64; 3],
    /// Angular velocity (presumably rad/s).
    pub gyro: [f64; 3],
}

/// Samples of the moving average applied to the accelerometer of the compact format (20 ms at
/// 1000 Hz). Its raw data carry the vibrations of the bike: on the X5 sample only 4% of the
/// readings are within 1 ± 0.08 g, the band in which the stabilization trusts the accelerometer
/// to correct the horizon (on the ONE X2's files 32%); averaged over 20 ms, 30%.
const COMPACT_ACC_SMOOTHING: usize = 20;

/// Centered moving average of the accelerometer over `width` samples (the gyroscope is left as is).
fn smooth_acc(samples: &mut [ImuSample], width: usize) {
    let n = samples.len();
    let mut sum = vec![[0.0f64; 3]; n + 1];
    for (i, s) in samples.iter().enumerate() {
        for k in 0..3 {
            sum[i + 1][k] = sum[i][k] + s.acc[k];
        }
    }
    for (i, s) in samples.iter_mut().enumerate() {
        let (a, b) = (i.saturating_sub(width / 2), (i + width.div_ceil(2)).min(n));
        for k in 0..3 {
            s.acc[k] = (sum[b][k] - sum[a][k]) / (b - a) as f64;
        }
    }
}

/// X5: what is left between the times of the IMU samples and those of the frames (ms). Measured on
/// the motion of the images against the gyroscope, the same in both lenses and for the whole video.
/// It is short, but vibrations are fast: without it the correction of the rolling shutter would
/// gain nothing. Measured in the same way, an X3 and an X4 have none.
const X5_SHIFT_MS: f64 = -0.9;

/// One entry of the compact format, brought to the units and axes of the ONE X2.
/// Measured on the X5 (video motion against the gyroscope): view x = −channel 2,
/// view y = channel 0, view z = −channel 1, for both sensors; the X2's sensor axes are
/// view x = −x, y = −z, z = −y, so the X2-equivalent sensor vector is (c2, c1, −c0).
fn compact_sample(v: &[u8], range: ImuRange) -> ImuSample {
    let c = |i: usize| f64::from(u16::from_le_bytes(v[8 + 2 * i..10 + 2 * i].try_into().unwrap())) - 32768.0;
    let x2_axes = |a: f64, b: f64, d: f64| [d, b, -a];
    let (acc, gyro) = (range.acc_g / 32768.0, (range.gyro_deg_s / 32768.0).to_radians());
    let t = u64::from_le_bytes(v[0..8].try_into().unwrap());
    ImuSample {
        ms: t as f64 / 1000.0,
        acc: x2_axes(c(0) * acc, c(1) * acc, c(2) * acc),
        gyro: x2_axes(c(3) * gyro, c(4) * gyro, c(5) * gyro),
    }
}

/// Looks for the IMU record in a part of the trailer that is not a chain of records: a header
/// (u16 id, u32 size) right after a payload of 20-byte entries that starts with increasing
/// microsecond times, about 1 ms apart.
fn find_imu(data: &[u8]) -> Option<Vec<u8>> {
    const ENTRY: usize = 20;
    (6..=data.len()).find_map(|end| {
        if data[end - 6..end - 4] != ID_IMU.to_le_bytes() {
            return None;
        }
        let n = u32::from_le_bytes(data[end - 4..end].try_into().unwrap()) as usize;
        let start = (end - 6).checked_sub(n)?;
        if !n.is_multiple_of(ENTRY) || n / ENTRY < 10 {
            return None;
        }
        let payload = &data[start..end - 6];
        let time = |k: usize| u64::from_le_bytes(payload[k * ENTRY..k * ENTRY + 8].try_into().unwrap());
        (1..10)
            .all(|k| time(k) > time(k - 1) && (300..5_000).contains(&(time(k) - time(k - 1))))
            .then(|| payload.to_vec())
    })
}

/// The first samples look like real IMU entries: milliseconds going up by a few at a time, finite
/// values, gyroscope under 50 rad/s and accelerometer nearly always between 0.2 and 5 g. Nearly:
/// strong vibrations (a motorcycle) take single samples of good files under 0.2 g.
fn plausible_imu(samples: &[ImuSample]) -> bool {
    let norm = |v: [f64; 3]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    let head = &samples[..samples.len().min(200)];
    let good_acc = head.iter().filter(|c| (0.2..5.0).contains(&norm(c.acc))).count();
    !head.is_empty()
        && head.windows(2).all(|w| w[1].ms > w[0].ms && w[1].ms - w[0].ms <= MAX_STEP_MS)
        && head.iter().all(|c| c.acc.iter().chain(&c.gyro).all(|x| x.is_finite()) && norm(c.gyro) < 50.0)
        && good_acc * 10 >= head.len() * 9
}

/// Longest time between two consecutive samples (ms): more than this is a gap.
const MAX_STEP_MS: f64 = 20.0;
/// Longest gap that is filled (ms): beyond this the times are not believable.
const MAX_GAP_MS: f64 = 120_000.0;

/// Puts the samples back in order of time, at a regular step. The camera sometimes loses a block of
/// samples and writes another one twice in its place: the copies are dropped and the gap is filled
/// with a still gyroscope and the accelerometer going from the mean before the gap to the mean
/// after it, so that the horizon stays about right and everything after the gap keeps its time.
/// Regular samples are returned as they are.
fn without_gaps(samples: Vec<ImuSample>) -> Vec<ImuSample> {
    if samples.windows(2).all(|w| (0.0..=MAX_STEP_MS).contains(&(w[1].ms - w[0].ms))) {
        return samples;
    }
    let mut sorted = samples.clone();
    sorted.sort_by(|a, b| a.ms.total_cmp(&b.ms));
    sorted.dedup_by(|a, b| a.ms == b.ms);
    let mut steps: Vec<f64> = sorted.windows(2).map(|w| w[1].ms - w[0].ms).collect();
    if !steps.iter().all(|d| *d <= MAX_GAP_MS) {
        return samples;
    }
    steps.sort_by(f64::total_cmp);
    let Some(&step) = steps.get(steps.len() / 2) else { return samples };

    let mean_acc = |s: &[ImuSample]| -> [f64; 3] {
        std::array::from_fn(|k| s.iter().map(|c| c.acc[k]).sum::<f64>() / s.len() as f64)
    };
    let around = ((500.0 / step) as usize).max(1);
    let mut out = Vec::with_capacity(sorted.len());
    for (i, c) in sorted.iter().enumerate() {
        if i > 0 && c.ms - sorted[i - 1].ms > MAX_STEP_MS {
            let (from, gap) = (sorted[i - 1].ms, c.ms - sorted[i - 1].ms);
            let before = mean_acc(&sorted[i.saturating_sub(around)..i]);
            let after = mean_acc(&sorted[i..(i + around).min(sorted.len())]);
            let n = (gap / step).round() as usize;
            out.extend((1..n).map(|k| {
                let f = k as f64 / n as f64;
                let acc = std::array::from_fn(|a| before[a] + (after[a] - before[a]) * f);
                ImuSample { ms: from + gap * f, acc, gyro: [0.0; 3] }
            }));
        }
        out.push(*c);
    }
    out
}

/// Opens a file and finds its trailer: the file, the size of the trailer (from its start to the end
/// of the file) and its version. `Ok(None)` if the file has none.
fn open_trailer(path: &Path) -> Result<Option<(File, u64, u32)>, String> {
    let mut f = File::open(path).map_err(|e| tr!("error-open-file", error = e.to_string()))?;
    let length = f.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    if length < FIXED_TAIL as u64 {
        return Ok(None);
    }
    let mut tail = [0u8; 40];
    f.seek(SeekFrom::End(-40)).map_err(|e| e.to_string())?;
    f.read_exact(&mut tail).map_err(|e| e.to_string())?;
    if &tail[8..] != MAGIC {
        return Ok(None);
    }
    let size = u32::from_le_bytes(tail[0..4].try_into().unwrap()) as u64;
    let version = u32::from_le_bytes(tail[4..8].try_into().unwrap());
    if size < FIXED_TAIL as u64 || size > length {
        return Err(tr!("error-trailer-invalid", size = size));
    }
    Ok(Some((f, size, version)))
}

impl Trailer {
    /// Reads the trailer from the end of the file. `Ok(None)` if the file has none.
    pub fn read(path: &Path) -> Result<Option<Self>, String> {
        let Some((mut f, size, version)) = open_trailer(path)? else { return Ok(None) };
        let mut data = vec![0u8; size as usize];
        f.seek(SeekFrom::End(-(size as i64))).map_err(|e| e.to_string())?;
        f.read_exact(&mut data).map_err(|e| e.to_string())?;
        Self::from_bytes(&data, version).map(Some)
    }

    /// Reads only the records `ids`, skipping the others: the IMU data is most of the trailer, slow
    /// to read from a camera when only the picture is wanted. If they are not all in the chain of
    /// records, reads the whole trailer.
    pub fn read_only(path: &Path, ids: &[u16]) -> Result<Option<Self>, String> {
        let Some((mut f, size, version)) = open_trailer(path)? else { return Ok(None) };
        let mut records: Vec<(u16, Vec<u8>)> = Vec::new();
        // bytes from the end of the file to the end of the record being read
        let mut from_end = FIXED_TAIL as u64;
        while records.len() < ids.len() && from_end + 6 <= size {
            let mut header = [0u8; 6];
            f.seek(SeekFrom::End(-(from_end as i64) - 6)).map_err(|e| e.to_string())?;
            f.read_exact(&mut header).map_err(|e| e.to_string())?;
            let id = u16::from_le_bytes(header[..2].try_into().unwrap());
            let n = u64::from(u32::from_le_bytes(header[2..].try_into().unwrap()));
            from_end += 6 + n;
            if from_end > size {
                break;
            }
            if ids.contains(&id) && !records.iter().any(|(i, _)| *i == id) {
                let mut data = vec![0u8; n as usize];
                f.seek(SeekFrom::End(-(from_end as i64))).map_err(|e| e.to_string())?;
                f.read_exact(&mut data).map_err(|e| e.to_string())?;
                records.push((id, data));
            }
        }
        if records.len() < ids.len() {
            return Self::read(path);
        }
        records.reverse();
        Ok(Some(Self { version, records }))
    }

    /// Parses the bytes of the whole trailer (from the start of the records to the magic included).
    /// Records are read backwards from the end; where the chain breaks (the X5 has other data
    /// mixed in), the IMU record is looked for by its header (`find_imu`).
    fn from_bytes(data: &[u8], version: u32) -> Result<Self, String> {
        let mut records = Vec::new();
        let mut end = data.len() - FIXED_TAIL;
        while end >= 6 {
            let id = u16::from_le_bytes(data[end - 6..end - 4].try_into().unwrap());
            let n = u32::from_le_bytes(data[end - 4..end].try_into().unwrap()) as usize;
            // a record that does not fit: the rest of the trailer is in another format (the
            // X5 has one before its records); what was read is kept
            let Some(start) = (end - 6).checked_sub(n) else {
                if records.is_empty() {
                    return Err(tr!("error-trailer-record", id = format!("0x{id:x}"), bytes = n));
                }
                break;
            };
            records.push((id, data[start..end - 6].to_vec()));
            end = start;
        }
        records.reverse();
        if !records.iter().any(|(i, _)| *i == ID_IMU)
            && let Some(imu) = find_imu(&data[..end])
        {
            records.push((ID_IMU, imu));
        }
        Ok(Self { version, records })
    }

    pub fn record(&self, id: u16) -> Option<&[u8]> {
        self.records.iter().find(|(i, _)| *i == id).map(|(_, d)| d.as_slice())
    }

    /// Serial number, model and firmware of the camera (record `0x101`).
    pub fn camera(&self) -> Option<Camera> {
        parse_camera(self.record(ID_INFO)?)
    }

    /// Part of the sensor used by the video (record `0x101`, field 27).
    pub fn sensor_crop(&self) -> Option<SensorCrop> {
        parse_sensor_crop(self.record(ID_INFO)?)
    }

    /// When the first frame of the video was taken, on the clock of the IMU samples (ms).
    /// Info record: field 24, in the unit of the IMU times, plus the correction of field 28 (ms).
    pub fn first_frame_ms(&self) -> Option<f64> {
        let unit = match self.imu_format()? {
            ImuFormat::Full => 1.0,
            ImuFormat::Compact => 1000.0,
        };
        let shift = if self.camera().is_some_and(|c| c.model.ends_with(" X5")) { X5_SHIFT_MS } else { 0.0 };
        let (time, correction) = parse_first_frame(self.record(ID_INFO)?)?;
        Some(time / unit + correction + shift)
    }

    /// How much longer the time between two frames is on the clock of the IMU samples than in the
    /// video, whose frame rate is a round number: some 0.003 % on an X3. It looks like nothing, but
    /// after ten minutes the gyroscope is 20 ms away from the image, and the view shakes. From the
    /// times of the frames (record `0x400`: microseconds and exposure in seconds, 16 bytes each, with
    /// a few frames from before the recording); 1 if they are missing or do not make sense.
    pub fn clock_scale(&self) -> f64 {
        const RATES: [f64; 12] =
            [24000.0 / 1001.0, 24.0, 25.0, 30000.0 / 1001.0, 30.0, 48.0, 50.0, 60000.0 / 1001.0, 60.0, 100.0, 120000.0 / 1001.0, 120.0];
        let (Some(first), Some(data)) = (self.first_frame_ms(), self.record(ID_FRAMES)) else { return 1.0 };
        if self.imu_format() != Some(ImuFormat::Compact) {
            return 1.0;
        }
        let times: Vec<f64> = data
            .chunks_exact(16)
            .map(|v| u64::from_le_bytes(v[..8].try_into().unwrap()) as f64 / 1000.0)
            .skip_while(|ms| *ms < first - 10.0)
            .collect();
        // long enough for the difference to be measured, and to matter
        if times.len() < 60 || (times[0] - first).abs() > 10.0 {
            return 1.0;
        }
        let n = times.len() - 1;
        let period = (times[n] - times[0]) / n as f64;
        let steady = times.iter().enumerate().all(|(i, ms)| (ms - times[0] - period * i as f64).abs() < 2.0);
        let nominal = RATES.iter().map(|r| 1000.0 / r).min_by(|a, b| (a - period).abs().total_cmp(&(b - period).abs())).unwrap();
        let scale = period / nominal;
        if steady && (scale - 1.0).abs() < 3e-4 { scale } else { 1.0 }
    }

    /// How long the camera takes to read one frame from the sensor, from the first row to the
    /// last (ms): info record, field 25. The rows are read from top to bottom in both lenses:
    /// the images of a ONE X2, an X3, an X4 and an X5 showed it, with durations that match the field.
    pub fn readout_ms(&self) -> Option<f64> {
        parse_readout(self.record(ID_INFO)?)
    }

    /// Format of the IMU record, if there is one that makes sense.
    fn imu_format(&self) -> Option<ImuFormat> {
        self.imu_with_format().map(|(f, _)| f)
    }

    /// IMU samples (record `0x300`) in the units and axes of the ONE X2 (milliseconds, g, rad/s,
    /// sensor axes of the X2), whatever the format of the file. Empty if the record is missing
    /// or in an unknown format: the first samples must look like real ones, otherwise the
    /// stabilization would get garbage.
    pub fn imu(&self) -> Vec<ImuSample> {
        self.imu_with_format().map(|(_, s)| s).unwrap_or_default()
    }

    fn imu_with_format(&self) -> Option<(ImuFormat, Vec<ImuSample>)> {
        let d = self.record(ID_IMU)?;
        let full: Vec<ImuSample> = d
            .chunks_exact(56)
            .map(|v| {
                let f = |i: usize| f64::from_le_bytes(v[8 + i * 8..16 + i * 8].try_into().unwrap());
                ImuSample {
                    ms: u64::from_le_bytes(v[0..8].try_into().unwrap()) as f64,
                    acc: [f(0), f(1), f(2)],
                    gyro: [f(3), f(4), f(5)],
                }
            })
            .collect();
        if d.len() % 56 == 0 && plausible_imu(&full) {
            return Some((ImuFormat::Full, without_gaps(full)));
        }
        let mut compact: Vec<ImuSample> = {
            let range = self.record(ID_INFO).and_then(parse_imu_range).unwrap_or(DEFAULT_IMU_RANGE);
            d.chunks_exact(20).map(|v| compact_sample(v, range)).collect()
        };
        if d.len() % 20 != 0 || !plausible_imu(&compact) {
            return None;
        }
        compact = without_gaps(compact);
        smooth_acc(&mut compact, COMPACT_ACC_SMOOTHING);
        Some((ImuFormat::Compact, compact))
    }

}

/// A field of a protobuf message: an integer or bytes (doubles and floats as their bits).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// The top-level fields (number, value) of a protobuf message, in order; `None` if the
/// message is cut or malformed.
fn fields(message: &[u8]) -> Option<Vec<(u64, Value<'_>)>> {
    fn varint(b: &[u8], i: &mut usize) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = *b.get(*i)?;
            *i += 1;
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(value);
            }
        }
        None
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < message.len() {
        let key = varint(message, &mut i)?;
        let value = match key & 7 {
            0 => Value::Number(varint(message, &mut i)?),
            1 => {
                let b = message.get(i..i + 8)?;
                i += 8;
                Value::Number(u64::from_le_bytes(b.try_into().ok()?))
            }
            5 => {
                let b = message.get(i..i + 4)?;
                i += 4;
                Value::Number(u64::from(u32::from_le_bytes(b.try_into().ok()?)))
            }
            2 => {
                let n = varint(message, &mut i)? as usize;
                let bytes = message.get(i..i.checked_add(n)?)?;
                i += n;
                Value::Bytes(bytes)
            }
            // groups (3, 4) are not used
            _ => return None,
        };
        out.push((key >> 3, value));
    }
    Some(out)
}

/// Reads the top-level text fields 1, 2, 3 of the info record (protobuf).
fn parse_camera(info: &[u8]) -> Option<Camera> {
    let mut camera = Camera::default();
    for (field, value) in fields(info)? {
        if let Value::Bytes(bytes) = value {
            let text = String::from_utf8_lossy(bytes).into_owned();
            match field {
                1 => camera.serial = text,
                2 => camera.model = text,
                3 => camera.firmware = text,
                _ => {}
            }
        }
    }
    (!camera.model.is_empty() || !camera.serial.is_empty()).then_some(camera)
}

/// Fields 24 and 28 of the info record: time of the first frame and its correction in ms (zero if
/// missing).
fn parse_first_frame(info: &[u8]) -> Option<(f64, f64)> {
    let (mut time, mut correction) = (None, 0.0);
    for (field, value) in fields(info)? {
        match (field, value) {
            (24, Value::Number(n)) => time = Some(n as f64),
            (28, Value::Number(n)) => correction = f64::from_bits(n),
            _ => {}
        }
    }
    time.filter(|_| f64::is_finite(correction)).map(|t| (t, correction))
}

/// Field 25 of the info record: duration of the sensor readout (ms), a float.
fn parse_readout(info: &[u8]) -> Option<f64> {
    let Value::Number(bits) = fields(info)?.into_iter().find(|(f, _)| *f == 25)?.1 else { return None };
    // a double that makes sense here always uses the upper half of its bits
    let ms = u32::try_from(bits).map_or_else(|_| f64::from_bits(bits), |b| f64::from(f32::from_bits(b)));
    (ms > 0.0 && ms < 100.0).then_some(ms)
}

/// Field 65 of the info record: a message with 1 = full scale of the accelerometer (g),
/// 2 = full scale of the gyroscope (degrees per second).
fn parse_imu_range(info: &[u8]) -> Option<ImuRange> {
    let Value::Bytes(message) = fields(info)?.into_iter().find(|(f, _)| *f == 65)?.1 else { return None };
    let mut range = ImuRange { acc_g: 0.0, gyro_deg_s: 0.0 };
    for (field, value) in fields(message)? {
        match (field, value) {
            (1, Value::Number(n)) => range.acc_g = n as f64,
            (2, Value::Number(n)) => range.gyro_deg_s = n as f64,
            _ => {}
        }
    }
    (range.acc_g > 0.0 && range.gyro_deg_s > 0.0).then_some(range)
}

/// Field 27 of the info record: a message with 1, 2 = side of a lens's square of the sensor,
/// 3, 4 = the part used by the video.
fn parse_sensor_crop(info: &[u8]) -> Option<SensorCrop> {
    let Value::Bytes(message) = fields(info)?.into_iter().find(|(f, _)| *f == 27)?.1 else { return None };
    let mut v = [0u32; 4];
    for (field, value) in fields(message)? {
        if let (1..=4, Value::Number(n)) = (field, value) {
            v[field as usize - 1] = u32::try_from(n).ok()?;
        }
    }
    let crop = SensorCrop { lens: [v[0], v[1]], used: [v[2], v[3]] };
    let valid = v.iter().all(|&x| x > 0) && crop.used[0] <= crop.lens[0] && crop.used[1] <= crop.lens[1];
    valid.then_some(crop)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::insta360::stabilization::Stabilizer;

    /// Camera and sensor crop of real files:
    /// `GYREX_VIDEO=/path/a.insv:/path/b.insv cargo test camera_of_real_files -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn camera_of_real_files() {
        let paths = std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO");
        for path in paths.split(':') {
            let t = Trailer::read(Path::new(path)).unwrap().expect("trailer");
            let (camera, crop) = (t.camera().expect("camera"), t.sensor_crop().expect("sensor crop"));
            println!("{path}: {} {} → {crop:?}", camera.model, camera.firmware);
        }
    }

    /// Reading only some records gives the same content as reading the whole trailer, also where the
    /// chain is broken before them.
    #[test]
    fn only_some_records() {
        let path = std::env::temp_dir().join(format!("gyrex_trailer_{}", std::process::id()));
        let write = |start: &[u8], records: &[(u16, Vec<u8>)]| {
            let mut t = start.to_vec();
            for (id, data) in records {
                t.extend_from_slice(data);
                t.extend_from_slice(&id.to_le_bytes());
                t.extend_from_slice(&(data.len() as u32).to_le_bytes());
            }
            t.extend_from_slice(&[0; 32]);
            t.extend_from_slice(&(t.len() as u32 + 40).to_le_bytes());
            t.extend_from_slice(&3u32.to_le_bytes());
            t.extend_from_slice(MAGIC);
            let mut file = b"the video comes first".to_vec();
            file.extend_from_slice(&t);
            std::fs::write(&path, file).unwrap();
        };
        let ids = [ID_INFO, ID_THUMBNAIL];
        let all = vec![(ID_IMU, vec![9; 5000]), (ID_THUMBNAIL, vec![2; 300]), (0x400, vec![4; 64]), (ID_INFO, vec![1; 40])];
        write(&[], &all);
        assert_eq!(Trailer::read(&path).unwrap().unwrap().records, all);
        assert_eq!(Trailer::read_only(&path, &ids).unwrap().unwrap().records, [all[1].clone(), all[3].clone()]);
        // no picture, and other data before the records: the whole trailer is read
        write(&[0xff; 20], &all[2..]);
        assert_eq!(Trailer::read_only(&path, &ids).unwrap().unwrap().records, all[2..]);
        std::fs::write(&path, vec![0; 200]).unwrap();
        assert!(Trailer::read_only(&path, &ids).unwrap().is_none());
        std::fs::remove_file(&path).unwrap();
    }

    /// The same on real files, with the times:
    /// `GYREX_FOLDER=/path cargo test only_some_records_of_real_files -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn only_some_records_of_real_files() {
        let folder = std::env::var("GYREX_FOLDER").expect("GYREX_FOLDER");
        let (mut some, mut all, mut files) = (std::time::Duration::ZERO, std::time::Duration::ZERO, 0);
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if !path.extension().is_some_and(|e| e == "insv") {
                continue;
            }
            let start = std::time::Instant::now();
            let a = Trailer::read_only(&path, &[ID_INFO, ID_THUMBNAIL]).unwrap();
            some += start.elapsed();
            let start = std::time::Instant::now();
            let b = Trailer::read(&path).unwrap();
            all += start.elapsed();
            assert_eq!(a.is_some(), b.is_some());
            if let (Some(a), Some(b)) = (a, b) {
                for id in [ID_INFO, ID_THUMBNAIL] {
                    assert!(a.record(id) == b.record(id), "{}: record {id:#x}", path.display());
                }
            }
            files += 1;
        }
        println!("{files} files: some records {some:?}, whole trailer {all:?}");
    }

    /// Time of the first frame and IMU range, as an X2 (first) and an X5 write them.
    #[test]
    fn gyro_fields_from_info() {
        let mut x2 = vec![0xc0, 0x01, 0xc9, 0x18, 0xe1, 0x01]; // field 24 = 3145, field 28 = -6.0
        x2.extend_from_slice(&(-6.0f64).to_le_bytes());
        assert_eq!(parse_first_frame(&x2), Some((3145.0, -6.0)));
        assert_eq!(parse_first_frame(&x2[..4]), Some((3145.0, 0.0)));
        assert_eq!(parse_first_frame(&x2[4..]), None);
        assert_eq!(parse_imu_range(&x2), None);
        let x5 = [0x8a, 0x04, 5, 0x08, 0x20, 0x10, 0xd0, 0x0f]; // field 65 = { 32, 2000 }
        assert_eq!(parse_imu_range(&x5), Some(ImuRange { acc_g: 32.0, gyro_deg_s: 2000.0 }));
        assert_eq!(parse_imu_range(&[0x8a, 0x04, 2, 0x08, 0x20]), None);
    }

    /// Duration of the sensor readout, written as a float or as a double.
    #[test]
    fn readout_from_info() {
        let mut float = vec![0xcd, 0x01]; // field 25
        float.extend_from_slice(&23.5f32.to_le_bytes());
        assert_eq!(parse_readout(&float), Some(23.5));
        let mut double = vec![0xc9, 0x01];
        double.extend_from_slice(&23.5f64.to_le_bytes());
        assert_eq!(parse_readout(&double), Some(23.5));
        assert_eq!(parse_readout(&[0xc8, 0x01, 0x00]), None);
        assert_eq!(parse_readout(&[0xc0, 0x01, 0x05]), None);
    }

    /// The first frame is on the clock of the samples, whatever the unit of the format.
    #[test]
    fn first_frame_on_the_imu_clock() {
        let info = |time: u64| {
            let mut d = vec![0xc0, 0x01];
            let mut n = time;
            while n >= 0x80 {
                d.push(n as u8 | 0x80);
                n >>= 7;
            }
            d.push(n as u8);
            d.extend_from_slice(&[0xe1, 0x01]);
            d.extend_from_slice(&1.5f64.to_le_bytes());
            d
        };
        let full: Vec<u8> = (0..200u64)
            .flat_map(|i| {
                let values = [0.0, 0.0, 1.0, 0.0, 0.0, 0.0f64];
                (1785 + 2 * i).to_le_bytes().into_iter().chain(values.into_iter().flat_map(f64::to_le_bytes)).collect::<Vec<u8>>()
            })
            .collect();
        let compact: Vec<u8> = (0..200u64)
            .flat_map(|i| {
                let values = [32768u16 + 1024, 32768, 32768, 32768, 32768, 32768];
                (1_785_000 + 1000 * i).to_le_bytes().into_iter().chain(values.into_iter().flat_map(u16::to_le_bytes)).collect::<Vec<u8>>()
            })
            .collect();
        for (imu, time) in [(full, 1900), (compact, 1_900_000)] {
            let t = Trailer { version: 3, records: vec![(ID_IMU, imu.clone()), (ID_INFO, info(time))] };
            assert_eq!(t.first_frame_ms(), Some(1901.5));
            // only the X5 has a shift of its own
            for (model, shift) in [("Insta360 X4", 0.0), ("Insta360 X5", X5_SHIFT_MS)] {
                let mut named = vec![0x12, model.len() as u8]; // field 2
                named.extend_from_slice(model.as_bytes());
                named.extend(info(time));
                let t = Trailer { version: 3, records: vec![(ID_IMU, imu.clone()), (ID_INFO, named)] };
                assert_eq!(t.first_frame_ms(), Some(1901.5 + shift));
            }
            assert!(Stabilizer::from_trailer(&t).is_some());
            // outside the samples, or not written: no stabilization
            for other in [info(time * 5), Vec::new()] {
                let t = Trailer { version: 3, records: vec![(ID_IMU, imu.clone()), (ID_INFO, other)] };
                assert!(Stabilizer::from_trailer(&t).is_none());
            }
        }
    }

    #[test]
    fn sensor_crop_from_info() {
        // the X2's: field 19 (video size) and field 27 as in its files
        let mut info = vec![0x9a, 0x01, 6, 0x08, 0x80, 0x1e, 0x10, 0x80, 0x0f];
        info.extend_from_slice(&[0xda, 0x01, 12, 0x08, 0xe0, 0x17, 0x10, 0xe0, 0x17, 0x18, 0xc0, 0x16, 0x20, 0xc0, 0x16]);
        assert_eq!(parse_sensor_crop(&info), Some(SensorCrop { lens: [3040, 3040], used: [2880, 2880] }));
        // without the field, or with a used part larger than the lens: nothing
        assert_eq!(parse_sensor_crop(&info[..9]), None);
        let bad = [0xda, 0x01, 6, 0x08, 0x0a, 0x10, 0x0a, 0x18, 0x14];
        assert_eq!(parse_sensor_crop(&bad), None);
    }

    /// IMU in another format (garbage when read as 56-byte entries) is left out.
    #[test]
    fn imu_plausibility() {
        let sample = |ms, acc: [f64; 3]| ImuSample { ms, acc, gyro: [0.01, -0.02, 0.0] };
        let good: Vec<ImuSample> = (0..10).map(|i| sample(1785.0 + 2.0 * i as f64, [0.3, -0.3, 1.0])).collect();
        assert!(plausible_imu(&good));
        let mut bad = good;
        bad[3].acc[1] = f64::NAN;
        assert!(!plausible_imu(&bad));
        let huge: Vec<ImuSample> = (0..10).map(|i| sample(617_643_602.0 + i as f64 * 1e9, [1e-300, 0.0, 0.0])).collect();
        assert!(!plausible_imu(&huge));
        assert!(!plausible_imu(&[]));
    }

    /// A few samples near zero g are vibrations, many are not an accelerometer.
    #[test]
    fn vibrations_are_plausible() {
        let with_low = |n: usize| -> Vec<ImuSample> {
            (0..200)
                .map(|i| {
                    let g = if i % 7 == 0 && i / 7 < n { 0.09 } else { 1.0 };
                    ImuSample { ms: 1785.0 + 2.0 * i as f64, acc: [0.0, 0.0, g], gyro: [0.5, 0.0, 0.0] }
                })
                .collect()
        };
        assert!(plausible_imu(&with_low(4)));
        assert!(!plausible_imu(&with_low(25)));
    }

    /// A block lost and another written twice in its place: regular times again, right values.
    #[test]
    fn lost_block() {
        let sample = |i: usize| ImuSample { ms: 1000.0 + 2.0 * i as f64, acc: [0.0, 0.0, 1.0], gyro: [i as f64, 0.0, 0.0] };
        let regular: Vec<ImuSample> = (0..1000).map(sample).collect();
        assert_eq!(without_gaps(regular.clone()), regular);
        // 300..400 lost, 400..500 twice
        let damaged = (0..300).chain(400..500).chain(400..1000).map(sample).collect();
        let fixed = without_gaps(damaged);
        assert_eq!(fixed.len(), 1000);
        for (i, c) in fixed.iter().enumerate() {
            assert!((c.ms - regular[i].ms).abs() < 1e-6, "{i}");
            let gyro = if (300..400).contains(&i) { 0.0 } else { i as f64 };
            assert_eq!(c.gyro[0], gyro, "{i}");
            assert!((c.acc[2] - 1.0).abs() < 1e-9);
        }
        // times that make no sense are not filled
        let mut wild: Vec<ImuSample> = (0..10).map(sample).collect();
        wild[9].ms = 1e12;
        assert_eq!(without_gaps(wild.clone()), wild);
    }

    /// Every video of a folder has a usable gyroscope, at regular times:
    /// `GYREX_FOLDER=... cargo test imu_of_real_files -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn imu_of_real_files() {
        let folder = std::env::var("GYREX_FOLDER").expect("missing GYREX_FOLDER");
        let (mut files, mut missing) = (0, Vec::new());
        let mut starts = Vec::new();
        for path in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if !name.starts_with("VID_") || !name.ends_with(".insv") {
                continue;
            }
            let Some(t) = Trailer::read_only(&path, &[ID_IMU, ID_INFO]).unwrap() else { continue };
            if t.record(ID_IMU).is_none() {
                continue; // the second file of a pair
            }
            files += 1;
            let imu = t.imu();
            if imu.is_empty() {
                missing.push(name);
                continue;
            }
            let start = t.first_frame_ms().expect("time of the first frame") - imu[0].ms;
            println!("{name}: first frame {start:.1} ms after the first sample, {:?}", t.record(ID_INFO).and_then(parse_imu_range));
            starts.push(start);
            let still = imu.iter().filter(|c| c.gyro == [0.0; 3]).count();
            if still > 100 {
                println!("{name}: {still} samples filled in, {} in all", imu.len());
            }
            assert!(imu.windows(2).all(|w| (0.0..=MAX_STEP_MS).contains(&(w[1].ms - w[0].ms))), "{name}");
        }
        println!("{files} files, without gyroscope: {missing:?}");
        starts.sort_by(f64::total_cmp);
        println!("first frame: {} files, {:?}..{:?} ms", starts.len(), starts.first(), starts.last());
        assert!(missing.is_empty());
    }

    /// The moving average keeps a constant and flattens an alternating vibration.
    #[test]
    fn acc_smoothing() {
        let mut s: Vec<ImuSample> = (0..100)
            .map(|i| ImuSample { ms: i as f64, acc: [0.0, if i % 2 == 0 { 3.0 } else { -1.0 }, 1.0], gyro: [0.0; 3] })
            .collect();
        smooth_acc(&mut s, 20);
        for c in &s[10..90] {
            assert!((c.acc[1] - 1.0).abs() < 1e-9 && (c.acc[2] - 1.0).abs() < 1e-9, "{c:?}");
        }
    }

    #[test]
    fn camera_from_info() {
        // field 1 "SN1", field 9 varint, field 2 "Insta360 ONE X2", field 25 double, field 3 "v1"
        let mut info = vec![0x0a, 3];
        info.extend_from_slice(b"SN1");
        info.extend_from_slice(&[0x48, 0x96, 0x01]);
        info.extend_from_slice(&[0x12, 15]);
        info.extend_from_slice(b"Insta360 ONE X2");
        info.push(0xc9);
        info.push(0x01);
        info.extend_from_slice(&1.5f64.to_le_bytes());
        info.extend_from_slice(&[0x1a, 2]);
        info.extend_from_slice(b"v1");
        let c = parse_camera(&info).unwrap();
        assert_eq!(c, Camera { serial: "SN1".into(), model: "Insta360 ONE X2".into(), firmware: "v1".into() });
        // truncated: what was read so far is kept only if complete
        assert_eq!(parse_camera(&info[..4]), None);
    }

    /// Builds a fake trailer with the given records.
    fn fake_trailer(records: &[(u16, &[u8])]) -> Vec<u8> {
        let mut d = Vec::new();
        for (id, content) in records {
            d.extend_from_slice(content);
            d.extend_from_slice(&id.to_le_bytes());
            d.extend_from_slice(&(content.len() as u32).to_le_bytes());
        }
        d.extend_from_slice(&[0; 32]);
        let size = (d.len() + 40) as u32;
        d.extend_from_slice(&size.to_le_bytes());
        d.extend_from_slice(&3u32.to_le_bytes());
        d.extend_from_slice(MAGIC);
        d
    }

    #[test]
    fn records_and_imu() {
        let mut imu = Vec::new();
        imu.extend_from_slice(&1785u64.to_le_bytes());
        for x in [0.1, 0.2, 1.0, 0.01, 0.02, 0.03f64] {
            imu.extend_from_slice(&x.to_le_bytes());
        }
        let data = fake_trailer(&[(ID_IMU, &imu), (ID_INFO, b"ciao")]);
        let t = Trailer::from_bytes(&data, 3).unwrap();
        assert_eq!(t.records.iter().map(|r| r.0).collect::<Vec<_>>(), [ID_IMU, ID_INFO]);
        assert_eq!(t.record(ID_INFO), Some(&b"ciao"[..]));
        let c = t.imu();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].ms, 1785.0);
        assert_eq!(c[0].acc, [0.1, 0.2, 1.0]);
        assert_eq!(c[0].gyro, [0.01, 0.02, 0.03]);
    }

    /// `GYREX_VIDEO=... cargo test real_trailer -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_trailer() {
        let path = std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO");
        let start = std::time::Instant::now();
        let t = Trailer::read(Path::new(&path)).unwrap().expect("no trailer");
        let imu = t.imu();
        println!(
            "versione {}, record {:x?}, {} campioni IMU ({}..{} ms), primo fotogramma {:?} ms, in {:.0} ms",
            t.version,
            t.records.iter().map(|r| (r.0, r.1.len())).collect::<Vec<_>>(),
            imu.len(),
            imu.first().unwrap().ms,
            imu.last().unwrap().ms,
            t.first_frame_ms(),
            start.elapsed().as_secs_f64() * 1000.0
        );
        assert!(imu.len() > 1000 && t.first_frame_ms().is_some());
    }
}
