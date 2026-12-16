//! Convert indexed or loose audio to WAVE, MP3 or BMU.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{ensure, Context, Result};
use aurora_formats::audio::{read_bmu, write_bmu};
use kq_edit::write_to_file;
use kq_format::ResType;
use odyssey_formats::audio::{Audio, AudioFormat};
use serde_json::json;

use crate::{container, edit_target::print_write_report, exit, parse_ref, read, Ctx};

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
enum Format {
    Wav,
    Mp3,
    Bmu,
}

impl Format {
    fn payload(self) -> AudioFormat {
        match self {
            Self::Wav => AudioFormat::Wave,
            Self::Mp3 | Self::Bmu => AudioFormat::Mp3,
        }
    }
}

#[derive(clap::Args)]
pub struct Args {
    /// An audio file or indexed WAVE, MP3, or BMU resource.
    target: String,
    /// Read the resource from the selected container.
    #[arg(long)]
    from: Option<String>,
    /// Output container.
    #[arg(short, long, value_enum)]
    format: Format,
    /// Write the converted audio to this path.
    #[arg(short, long)]
    output: PathBuf,
    /// Report the conversion plan without running FFmpeg or writing files.
    #[arg(long)]
    dry_run: bool,
    /// Skip backing up an existing output file.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let (source, bytes) = load(ctx, &args.target, args.from.as_deref())?;
    let (kind, wrapper, payload) = if bytes.starts_with(b"BMU ") {
        (AudioFormat::Mp3, "bmu".to_owned(), read_bmu(&bytes)?)
    } else {
        let audio = Audio::parse(&bytes).with_context(|| format!("reading {source}"))?;
        (
            audio.format(),
            format!("{:?}", audio.wrapper()),
            audio.payload(),
        )
    };
    let wanted = args.format.payload();
    if args.dry_run {
        if ctx.out.text {
            let action = if wanted == kind {
                "copy audio payload"
            } else {
                "transcode with FFmpeg"
            };
            println!(
                "{source} -> {} ({:?}, {action})",
                args.output.display(),
                args.format
            );
        } else {
            ctx.out.json_value(&json!({
                "source": source,
                "source_payload": input_format(kind),
                "source_wrapper": wrapper,
                "output": args.output,
                "output_format": format!("{:?}", args.format).to_ascii_lowercase(),
                "transcode": wanted != kind,
                "dry_run": true,
            }))?;
        }
        return Ok(exit::OK);
    }

    let converted;
    let payload = if wanted == kind {
        payload
    } else {
        converted = transcode(payload, kind, wanted)?;
        &converted
    };
    let output_bmu;
    let output = if matches!(args.format, Format::Bmu) {
        output_bmu = write_bmu(payload)?;
        &output_bmu
    } else {
        payload
    };
    let report = write_to_file(&args.output, output, args.no_backup)?;
    print_write_report(ctx, &report)?;
    Ok(exit::OK)
}

fn load(ctx: &Ctx, target: &str, from: Option<&str>) -> Result<(String, Vec<u8>)> {
    let path = Path::new(target);
    if from.is_none() && path.is_file() {
        return Ok((target.to_owned(), fs::read(path)?));
    }
    let (name, restype) = parse_ref(target, None)?;
    let types = ["wav", "bmu", "mp3"]
        .map(|extension| ResType::from_extension(extension).expect("audio resource type"));
    let index = ctx.index()?;
    let find = |kind| match from {
        Some(label) => {
            container::find(&index, &name, Some(kind), "--from", label).map_err(anyhow::Error::msg)
        }
        None => index
            .resolve(&name, Some(kind))
            .with_context(|| format!("{name}.{kind} was not found")),
    };
    let entry = match restype {
        Some(kind) => {
            ensure!(
                types.contains(&kind),
                "expected an indexed WAVE, BMU, or MP3 resource"
            );
            find(kind)?
        }
        None => types
            .into_iter()
            .find_map(|kind| find(kind).ok())
            .with_context(|| format!("no WAVE, BMU, or MP3 resource was found for {target}"))?,
    };
    Ok((index.virt_path(entry), read::read(&index, entry)?))
}

fn input_format(kind: AudioFormat) -> &'static str {
    match kind {
        AudioFormat::Wave => "wav",
        AudioFormat::Mp3 => "mp3",
    }
}

fn transcode(payload: &[u8], from: AudioFormat, to: AudioFormat) -> Result<Vec<u8>> {
    let work = tempfile::tempdir().context("creating audio conversion directory")?;
    let input = work.path().join("input");
    let output = work.path().join("output");
    fs::write(&input, payload)?;
    let codec = match to {
        AudioFormat::Wave => "pcm_s16le",
        AudioFormat::Mp3 => "libmp3lame",
    };
    let ffmpeg = env::var_os("KQ_FFMPEG").unwrap_or_else(|| "ffmpeg".into());
    let status = Command::new(ffmpeg)
        .args([
            "-v",
            "error",
            "-nostdin",
            "-xerror",
            "-protocol_whitelist",
            "file",
            "-f",
            input_format(from),
            "-i",
        ])
        .arg(input)
        .args([
            "-map",
            "0:a:0",
            "-map_metadata",
            "-1",
            "-codec:a",
            codec,
            "-f",
            input_format(to),
        ])
        .arg(&output)
        .stdout(Stdio::null())
        .output()
        .context("starting FFmpeg (install it on PATH or set KQ_FFMPEG)")?;
    ensure!(
        status.status.success(),
        "FFmpeg failed with {}: {}",
        status.status,
        String::from_utf8_lossy(&status.stderr).trim()
    );
    let bytes = fs::read(output)?;
    let audio = Audio::parse(&bytes).context("reading FFmpeg output")?;
    ensure!(
        audio.format() == to && audio.payload().len() == bytes.len(),
        "FFmpeg returned an unexpected audio container"
    );
    Ok(bytes)
}
