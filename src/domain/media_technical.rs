//! Technical evidence from already projected ARR metadata.
use super::super::{codec, Codec};
use serde::Serialize;
use serde_json::Value;

const MAX_AXIS: u32 = 32768;
const MAX_LANGUAGE_BYTES: usize = 160;
const MAX_BITRATE: u64 = 10_000_000_000;

/// Availability of declared fields across the inspected inventory.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Coverage {
    inspected: usize,
    dimensions: usize,
    bitrate: usize,
    bit_depth: usize,
    dynamic_range: usize,
    audio_codec: usize,
    audio_languages: usize,
    subtitles: usize,
    integrity_verified: bool,
}

/// Selected fields for one diagnostic finding.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Technical {
    width: Option<u32>,
    height: Option<u32>,
    profile_height: Option<u32>,
    /// Shared storage classification for the declared video codec.
    pub(super) video_codec: Codec,
    bit_depth: Option<u64>,
    bitrate: Option<u64>,
    dynamic_range: Option<&'static str>,
    audio_codec: Option<&'static str>,
    audio_channels: Option<serde_json::Number>,
    audio_languages: Option<String>,
    subtitles: Option<String>,
}

fn frame(value: &Value) -> Option<(u32, u32)> {
    let raw = value.as_str().filter(|v| v.len() <= 32)?;
    let (width, height) = raw.split_once(['x', 'X', '×'])?;
    let axis = |s: &str| {
        s.trim()
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=MAX_AXIS).contains(n))
    };
    Some((axis(width)?, axis(height)?))
}

fn profile(quality: Option<&str>) -> Option<u32> {
    let raw = quality?.trim();
    let mut heights = raw
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter_map(|s| match s.to_ascii_lowercase().as_str() {
            "2160p" | "4k" | "uhd" => Some(2160),
            "1080p" | "1080i" => Some(1080),
            "720p" => Some(720),
            _ => None,
        });
    let height = heights.next()?;
    heights.all(|h| h == height).then_some(height)
}

fn known(value: &Value, options: &[&'static str]) -> Option<&'static str> {
    let raw = value.as_str()?.trim();
    options
        .iter()
        .copied()
        .find(|s| raw.eq_ignore_ascii_case(s))
}

fn languages(value: &Value) -> Option<String> {
    let raw = value.as_str()?.trim();
    if raw.is_empty() || raw.len() > MAX_LANGUAGE_BYTES {
        return None;
    }
    let parts: Option<Vec<_>> = raw
        .split(" / ")
        .flat_map(|part| part.split(','))
        .map(|part| {
            let tag = part.trim();
            (!tag.is_empty() && tag.chars().all(|c| c.is_alphabetic() || " -()".contains(c)))
                .then_some(tag)
        })
        .collect();
    Some(parts?.join(" / "))
}

impl Coverage {
    /// Counts field availability once per identified file.
    pub(super) fn observe(&mut self, data: &Value, quality: Option<&str>) -> Technical {
        let (width, height) = frame(&data["resolution"]).unzip();
        let ranges = ["HDR10", "HDR10+", "HDR", "HLG", "Dolby Vision", "DV", "SDR"];
        let codecs = [
            "AAC",
            "AC3",
            "AC-3",
            "EAC3",
            "E-AC-3",
            "DTS",
            "DTS-HD MA",
            "TrueHD",
            "Opus",
            "FLAC",
            "MP3",
            "PCM",
        ];
        let evidence = Technical {
            width,
            height,
            profile_height: profile(quality),
            video_codec: codec(data["videoCodec"].as_str()),
            bit_depth: data["videoBitDepth"]
                .as_u64()
                .filter(|d| (1..=32).contains(d)),
            bitrate: data["videoBitrate"]
                .as_u64()
                .filter(|b| (1..=MAX_BITRATE).contains(b)),
            dynamic_range: known(&data["videoDynamicRangeType"], &ranges)
                .or_else(|| known(&data["videoDynamicRange"], &ranges)),
            audio_codec: known(&data["audioCodec"], &codecs),
            audio_channels: data["audioChannels"]
                .as_number()
                .filter(|n| n.as_f64().is_some_and(|v| v > 0.0 && v <= 64.0))
                .cloned(),
            audio_languages: languages(&data["audioLanguages"]),
            subtitles: languages(&data["subtitles"]),
        };
        self.inspected += 1;
        self.dimensions += usize::from(width.is_some());
        self.bitrate += usize::from(evidence.bitrate.is_some());
        self.bit_depth += usize::from(evidence.bit_depth.is_some());
        self.dynamic_range += usize::from(evidence.dynamic_range.is_some());
        self.audio_codec += usize::from(evidence.audio_codec.is_some());
        self.audio_languages += usize::from(evidence.audio_languages.is_some());
        self.subtitles += usize::from(evidence.subtitles.is_some());
        evidence
    }
}

impl Technical {
    /// Flags only landscape frames within a lower tier on both axes.
    pub(super) fn conflict(&self) -> bool {
        let (Some(w), Some(h)) = (self.width, self.height) else {
            return false;
        };
        w > h
            && match self.profile_height {
                Some(2160) => w <= 1920 && h <= 1080,
                Some(1080) => w <= 1280 && h <= 720,
                _ => false,
            }
    }
}
