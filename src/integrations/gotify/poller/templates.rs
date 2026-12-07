use serde_json::Value;

// A line is omitted when a referenced optional value is absent.
pub(super) fn render_line(
    template: &str,
    values: &[(&str, &str)],
) -> Result<Option<String>, &'static str> {
    let mut output = String::new();
    let mut rest = template;
    let mut missing = false;
    while let Some((literal, variable)) = rest.split_once('{') {
        if literal.contains('}') {
            return Err("Invalid notification template");
        }
        output.push_str(literal);
        let (name, tail) = variable
            .split_once('}')
            .ok_or("Unclosed template variable")?;
        let value = values
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| *value)
            .ok_or("Unknown notification variable")?;
        missing |= value.trim().is_empty();
        output.push_str(value);
        rest = tail;
    }
    if rest.contains('}') {
        return Err("Invalid notification template");
    }
    output.push_str(rest);
    Ok((!missing).then_some(output))
}

pub(super) fn detailed(item: &crate::recent_media::RecentItem, page: &Value) -> Option<String> {
    let metadata = page.get("items")?.as_array()?.iter().find(|value| {
        value.get("id").is_some_and(|id| {
            id.as_str() == Some(item.id.as_str())
                || id.as_u64().is_some_and(|n| n.to_string() == item.id)
        })
    })?;
    let number = |key: &str| {
        metadata
            .get(key)
            .and_then(Value::as_u64)
            .map(|n| n.to_string())
            .unwrap_or_default()
    };
    let tags = |key: &str| {
        metadata
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let year = number("year");
    let duration = metadata
        .get("duration")
        .and_then(Value::as_u64)
        .filter(|n| *n >= 60000)
        .map(|n| (n / 60000).to_string())
        .unwrap_or_default();
    let genres = tags("genres");
    let collections = tags("collections");
    let summary: String = metadata
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .chars()
        .take(2000)
        .collect();
    let season = number("parentIndex");
    let episode = metadata
        .get("index")
        .and_then(Value::as_u64)
        .map(|n| format!("{n:02}"))
        .unwrap_or_default();
    let series = metadata
        .get("series")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let resolution = metadata
        .get("media")
        .and_then(Value::as_array)
        .filter(|a| a.len() == 1)
        .and_then(|a| a.first())
        .and_then(|m| m.get("resolution"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let values = [
        ("title", item.title.as_str()),
        ("year", year.as_str()),
        ("duration", duration.as_str()),
        ("genres", genres.as_str()),
        ("collections", collections.as_str()),
        ("summary", summary.as_str()),
        ("show_name", series),
        ("season_num", season.as_str()),
        ("episode_num00", episode.as_str()),
        ("video_full_resolution", resolution),
    ];
    let heading = if item.kind == "episode" && !series.is_empty() {
        "𝐓𝐢𝐭𝐫𝐞 : {show_name}"
    } else if year.is_empty() {
        "𝐓𝐢𝐭𝐫𝐞 : {title}"
    } else {
        "𝐓𝐢𝐭𝐫𝐞 : {title} ({year})"
    };
    let mut lines = vec![
        heading,
        "𝐃𝐮𝐫𝐞𝐞 : {duration} min",
        "𝐑𝐞𝐬𝐨𝐥𝐮𝐭𝐢𝐨𝐧 : {video_full_resolution}",
        "𝐆𝐞𝐧𝐫𝐞 : {genres}",
        "𝐂𝐨𝐥𝐥𝐞𝐜𝐭𝐢𝐨𝐧 : {collections}",
    ];
    if item.kind == "episode" {
        lines.push("𝐒𝐚𝐢𝐬𝐨𝐧 : {season_num} · 𝐄𝐩𝐢𝐬𝐨𝐝𝐞 : {episode_num00}");
    }
    lines.push("𝐒𝐲𝐧𝐨𝐩𝐬𝐢𝐬 : {summary}");
    Some(
        lines
            .into_iter()
            .filter_map(|line| render_line(line, &values).ok().flatten())
            .collect::<Vec<_>>()
            .join("\n\n"),
    )
}
