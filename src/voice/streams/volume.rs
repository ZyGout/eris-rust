//! `VolumeTransformer`: scales 16-bit PCM by a volume (Eris's `VolumeTransformer`).

use super::base_transformer::{BaseTransformer, Step, TransformOutput, Transformer, TransformerOptions};
use crate::error::{Error, Result};

/// The volume transformer of the inline volume pipeline.
#[derive(Debug)]
pub struct VolumeTransformer {
    base: BaseTransformer,
    remainder: Vec<u8>,
    volume: f64,
    db: f64,
}

impl Default for VolumeTransformer {
    fn default() -> Self {
        Self::new(TransformerOptions::default())
    }
}

/// The gain of a volume: `log2(1 + volume)`, as Eris computes it.
fn gain(volume: f64) -> f64 {
    10.0 * (1.0 + volume).ln() / 6.931471805599453
}

/// Checks a volume level (Eris throws `Invalid volume level: <volume>` for `NaN` or a negative
/// value).
pub(crate) fn check_volume(volume: f64) -> Result<f64> {
    if volume.is_nan() || volume < 0.0 {
        return Err(Error::Voice(format!("Invalid volume level: {volume}")));
    }
    Ok(volume)
}

impl VolumeTransformer {
    /// A volume transformer at volume 1.0 (samples unchanged).
    pub fn new(options: TransformerOptions) -> Self {
        Self {
            base: BaseTransformer::new(options),
            remainder: Vec::new(),
            volume: 1.0,
            db: gain(1.0),
        }
    }

    /// The volume.
    pub fn volume(&self) -> f64 {
        self.volume
    }

    /// The gain applied to the samples (Eris's `db`).
    pub fn db(&self) -> f64 {
        self.db
    }

    /// Sets the volume and its gain: 0 gives silence, 1 keeps the level, 3 doubles it.
    pub fn set_volume(&mut self, volume: f64) -> Result<()> {
        self.volume = check_volume(volume)?;
        self.db = gain(self.volume);
        Ok(())
    }
}

impl Transformer for VolumeTransformer {
    fn base(&self) -> &BaseTransformer {
        &self.base
    }

    fn transform(&mut self, chunk: &[u8], out: &mut TransformOutput) -> Result<Step> {
        let mut buf = std::mem::take(&mut self.remainder);
        buf.extend_from_slice(chunk);
        if buf.len() < 2 {
            // A lone byte waits for the next chunk (Eris drops it when it is the whole input).
            self.remainder = buf;
            return Ok(Step::Next);
        }
        if buf.len() % 2 == 1 {
            self.remainder = buf.split_off(buf.len() - 1);
        }
        let scaled = buf
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|s| {
                let sample = f64::from(i16::from_le_bytes(*s));
                let num = to_int32(self.db * sample);
                #[allow(clippy::cast_possible_truncation)]
                (num.clamp(-32767, 32767) as i16).to_le_bytes()
            })
            .collect();
        out.packets.push(scaled);
        Ok(Step::Held)
    }
}

/// JavaScript's `~~x` (ToInt32): truncated toward zero, wrapped modulo 2^32; `NaN` and the
/// infinities give 0 (so an infinite volume is silence, as in Eris).
fn to_int32(x: f64) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    #[allow(clippy::cast_possible_truncation)]
    let wrapped = x.trunc().rem_euclid(4_294_967_296.0) as i64;
    #[allow(clippy::cast_possible_truncation)]
    if wrapped >= 2_147_483_648 {
        (wrapped - 4_294_967_296) as i32
    } else {
        wrapped as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_follows_javascripts_to_int32() {
        assert_eq!((to_int32(1.9), to_int32(-1.9)), (1, -1));
        assert_eq!((to_int32(f64::INFINITY), to_int32(f64::NAN)), (0, 0));
        // 3e9 wraps to a negative int32, which Eris then clamps to -32767.
        assert_eq!(to_int32(3e9), -1_294_967_296);
        let mut t = VolumeTransformer::default();
        t.set_volume(f64::INFINITY).unwrap();
        let mut out = TransformOutput::default();
        t.transform(&[0x10, 0x00, 0xF0, 0xFF], &mut out).unwrap();
        assert_eq!(out.packets[0], vec![0, 0, 0, 0], "an infinite volume is silence");
    }

    fn samples(values: &[i16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn read(bytes: &[u8]) -> Vec<i16> {
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect()
    }

    // parity: VolumeTransformer.constructor:default-volume, VolumeTransformer.setVolume:gain, VolumeTransformer.setVolume:numeric, VolumeTransformer.setVolume:invalid
    #[test]
    fn volume_and_gain() {
        let mut t = VolumeTransformer::default();
        assert_eq!(t.volume(), 1.0);
        assert!((t.db() - 1.0).abs() < 1e-12);
        t.set_volume(0.0).unwrap();
        assert_eq!(t.db(), 0.0);
        t.set_volume(3.0).unwrap();
        assert!((t.db() - 2.0).abs() < 1e-12);
        assert_eq!(t.set_volume(-1.0).unwrap_err().to_string(), "Invalid volume level: -1");
        assert_eq!(
            t.set_volume(f64::NAN).unwrap_err().to_string(),
            "Invalid volume level: NaN"
        );
        assert_eq!(t.volume(), 3.0);
    }

    // parity: VolumeTransformer._transform:scale, VolumeTransformer._transform:clamp, VolumeTransformer._transform:push
    #[test]
    fn scales_and_clamps() {
        let mut t = VolumeTransformer::default();
        t.set_volume(3.0).unwrap();
        let mut out = TransformOutput::default();
        let step = t.transform(&samples(&[100, -7, 20000, -20000]), &mut out).unwrap();
        assert_eq!(step, Step::Held);
        assert_eq!(read(&out.packets[0]), vec![200, -14, 32767, -32767]);
        let mut t = VolumeTransformer::default();
        t.set_volume(0.5).unwrap();
        let mut out = TransformOutput::default();
        t.transform(&samples(&[3, -3]), &mut out).unwrap();
        // gain 0.585: 1.75 and -1.75 truncate toward zero.
        assert_eq!(read(&out.packets[0]), vec![1, -1]);
    }

    // parity: VolumeTransformer._transform:remainder, VolumeTransformer._transform:odd, VolumeTransformer._transform:single-byte
    #[test]
    fn keeps_odd_bytes() {
        let mut t = VolumeTransformer::default();
        let mut out = TransformOutput::default();
        let data = samples(&[1000, 2000, 3000]);
        assert_eq!(t.transform(&data[..1], &mut out).unwrap(), Step::Next);
        assert!(out.packets.is_empty());
        t.transform(&data[1..4], &mut out).unwrap();
        t.transform(&data[4..], &mut out).unwrap();
        let all: Vec<u8> = out.packets.concat();
        assert_eq!(read(&all), vec![1000, 2000, 3000]);
    }
}
