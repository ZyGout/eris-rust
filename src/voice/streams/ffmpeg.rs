//! The two FFmpeg converters (Eris's `FFmpegOggTransformer` and `FFmpegPCMTransformer`): FFmpeg
//! processes that turn any input into Ogg Opus, or into 16-bit stereo PCM.

use super::ffmpeg_duplex::{FfmpegDuplex, FfmpegOptions};
use crate::error::{Error, Result};

/// Options of the converters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConverterOptions {
    /// The FFmpeg (or avconv) program; required.
    pub command: Option<String>,
    /// The input, a path or URL FFmpeg reads itself (default `-`, stdin).
    pub input: Option<String>,
    /// Arguments placed before `-i`.
    pub input_args: Vec<String>,
    /// Arguments placed after the input.
    pub encoder_args: Vec<String>,
    /// The input format; `pcm` adds the raw PCM input flags (Ogg converter).
    pub format: Option<String>,
    /// Opus frame duration in milliseconds (Ogg converter, default 60).
    pub frame_duration: Option<u32>,
    /// Output sampling rate (PCM converter, default 48000).
    pub sampling_rate: Option<u32>,
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

fn command(options: &ConverterOptions) -> Result<String> {
    // Eris tests the command for truth: an empty one is none.
    options
        .command
        .clone()
        .filter(|c| !c.is_empty())
        .ok_or_else(|| Error::Voice("Invalid converter command".to_string()))
}

/// The program and arguments of the Ogg Opus converter.
pub fn ffmpeg_ogg_args(options: &ConverterOptions) -> Result<(String, Vec<String>)> {
    let command = command(options)?;
    let frame_duration = options.frame_duration.unwrap_or(60);
    let mut args = strings(&["-analyzeduration", "0", "-loglevel", "24"]);
    args.extend(options.input_args.iter().cloned());
    if options.format.as_deref() == Some("pcm") {
        args.extend(strings(&["-f", "s16le", "-ar", "48000", "-ac", "2"]));
    }
    args.extend([
        "-i".to_string(),
        options
            .input
            .clone()
            .filter(|i| !i.is_empty())
            .unwrap_or_else(|| "-".into()),
        "-vn".into(),
    ]);
    args.extend(options.encoder_args.iter().cloned());
    args.extend(strings(&["-c:a", "libopus", "-vbr", "on", "-frame_duration"]));
    args.push(frame_duration.to_string());
    args.extend(strings(&["-f", "ogg", "-"]));
    Ok((command, args))
}

/// Spawns FFmpeg converting any input to Ogg Opus (Eris's `FFmpegOggTransformer`).
pub fn ffmpeg_ogg_transformer(options: &ConverterOptions) -> Result<FfmpegDuplex> {
    let (command, args) = ffmpeg_ogg_args(options)?;
    FfmpegDuplex::create(command, &args, &FfmpegOptions::default())
}

/// The program and arguments of the PCM converter.
pub fn ffmpeg_pcm_args(options: &ConverterOptions) -> Result<(String, Vec<String>)> {
    let command = command(options)?;
    let sampling_rate = options.sampling_rate.unwrap_or(48000);
    let mut args = strings(&["-analyzeduration", "0", "-loglevel", "24"]);
    args.extend(options.input_args.iter().cloned());
    args.extend([
        "-i".to_string(),
        options
            .input
            .clone()
            .filter(|i| !i.is_empty())
            .unwrap_or_else(|| "-".into()),
        "-vn".into(),
    ]);
    args.extend(options.encoder_args.iter().cloned());
    args.extend(strings(&["-f", "s16le", "-ar"]));
    args.push(sampling_rate.to_string());
    args.extend(strings(&["-ac", "2", "-"]));
    Ok((command, args))
}

/// Spawns FFmpeg converting any input to 16-bit stereo PCM (Eris's `FFmpegPCMTransformer`).
pub fn ffmpeg_pcm_transformer(options: &ConverterOptions) -> Result<FfmpegDuplex> {
    let (command, args) = ffmpeg_pcm_args(options)?;
    FfmpegDuplex::create(command, &args, &FfmpegOptions::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> ConverterOptions {
        ConverterOptions {
            command: Some("ffmpeg".into()),
            ..ConverterOptions::default()
        }
    }

    // parity: js:lib/voice/streams/FFmpegOggTransformer.js#exports:no-command, js:lib/voice/streams/FFmpegOggTransformer.js#exports:frame-duration, js:lib/voice/streams/FFmpegOggTransformer.js#exports:input-args, js:lib/voice/streams/FFmpegOggTransformer.js#exports:pcm-input, js:lib/voice/streams/FFmpegOggTransformer.js#exports:input, js:lib/voice/streams/FFmpegOggTransformer.js#exports:output-args, js:lib/voice/streams/FFmpegOggTransformer.js#exports:options-default
    #[test]
    fn ogg_arguments() {
        assert_eq!(
            ffmpeg_ogg_args(&ConverterOptions::default()).unwrap_err().to_string(),
            "Invalid converter command"
        );
        // Eris tests the command and the input for truth: empty strings are none.
        let empty = ConverterOptions {
            command: Some(String::new()),
            ..ConverterOptions::default()
        };
        assert!(ffmpeg_ogg_args(&empty).is_err());
        let stdin = ConverterOptions {
            input: Some(String::new()),
            ..opts()
        };
        assert!(ffmpeg_ogg_args(&stdin).unwrap().1.join(" ").contains("-i - -vn"));
        let (cmd, args) = ffmpeg_ogg_args(&opts()).unwrap();
        assert_eq!(cmd, "ffmpeg");
        assert_eq!(
            args.join(" "),
            "-analyzeduration 0 -loglevel 24 -i - -vn -c:a libopus -vbr on -frame_duration 60 -f ogg -"
        );
        let (_, args) = ffmpeg_ogg_args(&ConverterOptions {
            input: Some("song.mp3".into()),
            input_args: vec!["-ss".into(), "5".into()],
            encoder_args: vec!["-af".into(), "volume=2".into()],
            format: Some("pcm".into()),
            frame_duration: Some(20),
            ..opts()
        })
        .unwrap();
        assert_eq!(
            args.join(" "),
            "-analyzeduration 0 -loglevel 24 -ss 5 -f s16le -ar 48000 -ac 2 -i song.mp3 -vn -af volume=2 -c:a libopus -vbr on -frame_duration 20 -f ogg -"
        );
    }

    // parity: js:lib/voice/streams/FFmpegPCMTransformer.js#exports:no-command, js:lib/voice/streams/FFmpegPCMTransformer.js#exports:sampling-rate, js:lib/voice/streams/FFmpegPCMTransformer.js#exports:input-args, js:lib/voice/streams/FFmpegPCMTransformer.js#exports:output-args, js:lib/voice/streams/FFmpegPCMTransformer.js#exports:options-default
    #[test]
    fn pcm_arguments() {
        assert_eq!(
            ffmpeg_pcm_args(&ConverterOptions::default()).unwrap_err().to_string(),
            "Invalid converter command"
        );
        let (_, args) = ffmpeg_pcm_args(&opts()).unwrap();
        assert_eq!(
            args.join(" "),
            "-analyzeduration 0 -loglevel 24 -i - -vn -f s16le -ar 48000 -ac 2 -"
        );
        let (_, args) = ffmpeg_pcm_args(&ConverterOptions {
            input: Some("https://x/y.ogg".into()),
            input_args: vec!["-re".into()],
            encoder_args: vec!["-af".into(), "volume=2".into()],
            sampling_rate: Some(24000),
            ..opts()
        })
        .unwrap();
        assert_eq!(
            args.join(" "),
            "-analyzeduration 0 -loglevel 24 -re -i https://x/y.ogg -vn -af volume=2 -f s16le -ar 24000 -ac 2 -"
        );
    }

    // parity: js:lib/voice/streams/FFmpegOggTransformer.js#exports:spawn, js:lib/voice/streams/FFmpegPCMTransformer.js#exports:spawn
    #[tokio::test]
    async fn spawns_the_command() {
        for spawn in [ffmpeg_ogg_transformer, ffmpeg_pcm_transformer] {
            let err = spawn(&ConverterOptions {
                command: Some("eris-no-ffmpeg".into()),
                ..ConverterOptions::default()
            })
            .unwrap_err();
            assert!(err.to_string().starts_with("Failed to start eris-no-ffmpeg"));
        }
    }
}
