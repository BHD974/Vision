use super::{ArrClient, HistoryEvent, Source, ERRORS};
use serde_json::Value;
use std::collections::BTreeSet;

pub(super) async fn imported_file(
    client: &ArrClient<'_>,
    source: Source,
    event: &HistoryEvent,
) -> Option<Value> {
    let data = event.data.as_ref()?;
    let id = data
        .get("fileId")
        .or_else(|| data.get("FileId"))
        .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
        .filter(|id| *id > 0)?;
    let resource = match source {
        Source::Radarr => "moviefile",
        Source::Sonarr => "episodefile",
        Source::Lidarr => return None,
    };
    let file: Value = client
        .get_json(&format!("/api/v3/{resource}/{id}"), ERRORS)
        .await
        .ok()?;
    (file["id"].as_u64() == Some(id)).then_some(file)
}

pub(in super::super) fn codec(value: &str) -> Option<&'static str> {
    match value
        .to_ascii_lowercase()
        .replace(['.', '-', ' '], "")
        .as_str()
    {
        "av1" => Some("AV1"),
        "h264" | "x264" | "avc" => Some("H264"),
        "h265" | "x265" | "hevc" => Some("H265"),
        "vc1" | "wvc1" => Some("VC-1"),
        "vp9" => Some("VP9"),
        "mpeg2" | "mpeg2video" => Some("MPEG-2"),
        _ => None,
    }
}

fn language(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "fr" | "fra" | "fre" | "french" => Some("fr"),
        "en" | "eng" | "english" => Some("en"),
        "ja" | "jpn" | "japanese" => Some("ja"),
        "es" | "spa" | "spanish" => Some("es"),
        "de" | "deu" | "ger" | "german" => Some("de"),
        "it" | "ita" | "italian" => Some("it"),
        "ko" | "kor" | "korean" => Some("ko"),
        "zh" | "zho" | "chi" | "chinese" => Some("zh"),
        _ => None,
    }
}

pub(in super::super) fn fields(file: &Value, locale: &str) -> String {
    let info = &file["mediaInfo"];
    let mut out = String::new();
    if let Some(resolution) = info["resolution"].as_str().filter(|v| {
        !v.is_empty() && v.len() <= 32 && v.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ')
    }) {
        out.push_str(&format!("\n𝐑𝐞́𝐬𝐨𝐥𝐮𝐭𝐢𝐨𝐧 : {resolution}"));
    }
    let mut video = Vec::new();
    if let Some(name) = info["videoCodec"].as_str().and_then(codec) {
        video.push(name);
    }
    for key in ["videoDynamicRangeType", "videoDynamicRange"] {
        if let Some(value) = info[key].as_str() {
            let value = value.to_ascii_lowercase();
            for (matched, label) in [
                (
                    value.contains("dolby vision") || value.contains("dovi") || value == "dv",
                    "DV",
                ),
                (
                    value.contains("hdr10+") || value.contains("hdr10plus"),
                    "HDR10+",
                ),
                (
                    value.contains("hdr10")
                        && !value.contains("hdr10+")
                        && !value.contains("hdr10plus"),
                    "HDR10",
                ),
                (value == "hdr", "HDR"),
                (value == "hlg", "HLG"),
            ] {
                if matched && !video.contains(&label) {
                    video.push(label);
                }
            }
        }
    }
    if video.len() > 1 {
        video.retain(|v| *v != "HDR");
    }
    if !video.is_empty() {
        out.push_str(&format!("\n𝐂𝐨𝐝𝐞𝐜 : {}", video.join(" · ")));
    }
    if let Some(raw) = info["audioLanguages"].as_str() {
        let values: Vec<_> = raw
            .split(['/', ',', ';', '|'])
            .filter(|v| !v.trim().is_empty())
            .collect();
        let languages: BTreeSet<_> = values.iter().filter_map(|v| language(v)).collect();
        if !languages.is_empty() && values.iter().all(|v| language(v).is_some()) {
            let suffix = if languages.len() > 1 { " (MULTi)" } else { "" };
            out.push_str(&format!(
                "\n𝐋𝐚𝐧𝐠𝐮𝐞𝐬 : {}{suffix}",
                languages
                    .into_iter()
                    .map(|code| crate::i18n::translate(
                        locale,
                        &format!("notification.audio.{code}")
                    ))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect::<Vec<_>>()
                    .join(" · ")
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn actual_media_info_only() {
        let file = json!({"mediaInfo":{"videoCodec":"HEVC","videoDynamicRangeType":"Dolby Vision HDR10+","audioLanguages":"fra/jpn","resolution":"2160p"}});
        let result = fields(&file, "fr");
        assert!(result.contains("H265 · DV · HDR10+"));
        assert!(result.contains("Français · Japonais (MULTi)"));
        assert!(result.contains("2160p"));
        assert!(fields(&file, "en").contains("French · Japanese (MULTi)"));
        assert!(fields(&file, "de").contains("Französisch · Japanisch (MULTi)"));
        assert!(fields(&json!({"relativePath":"MULTi AV1 HDR10.mkv"}), "fr").is_empty());
    }

    #[test]
    fn subtitles_and_unknown_audio_are_not_claimed() {
        assert!(fields(
            &json!({"mediaInfo":{"audioLanguages":"und","subtitles":"fra"}}),
            "fr"
        )
        .is_empty());
    }
}
