use super::*;
use std::collections::{HashMap, HashSet};

pub(super) struct Accumulator {
    result: Inventory,
    ids: HashSet<u64>,
    incomplete: bool,
}

fn empty_library() -> LibraryInventory {
    LibraryInventory {
        file_count: 0,
        known_file_count: 0,
        known_bytes: Some(0),
        complete_bytes: None,
    }
}

fn add_size(total: &mut Option<u64>, size: Option<u64>) {
    if let Some(size) = size {
        *total = total.and_then(|value| value.checked_add(size));
    }
}

impl Accumulator {
    pub(super) fn new() -> Self {
        Self {
            result: Inventory {
                file_count: 0,
                known_file_count: 0,
                known_bytes: Some(0),
                complete_bytes: None,
                duplicate_count: 0,
                invalid_identity_count: 0,
                codecs: BTreeMap::new(),
                resolutions: BTreeMap::new(),
                libraries: BTreeMap::new(),
                largest: Vec::new(),
            },
            ids: HashSet::new(),
            incomplete: false,
        }
    }

    pub(super) fn add(&mut self, movie: &Value) {
        let Some(id) = movie.get("id").and_then(Value::as_u64).filter(|id| *id > 0) else {
            self.result.invalid_identity_count += 1;
            return;
        };
        if self.ids.len() >= 1_000_000 {
            self.incomplete = true;
            return;
        }
        if !self.ids.insert(id) {
            self.result.duplicate_count += 1;
            return;
        }
        let size = movie.get("size").and_then(Value::as_u64);
        let current_codec = codec(movie.get("videoCodec").and_then(Value::as_str));
        let res = resolution(movie.get("quality").and_then(Value::as_str));
        let root = movie
            .get("rootFolderPath")
            .and_then(Value::as_str)
            .filter(|root| !root.trim().is_empty())
            .unwrap_or("Non classés");
        let library = self
            .result
            .libraries
            .entry(root.to_owned())
            .or_insert_with(empty_library);
        library.file_count += 1;
        self.result.file_count += 1;
        if size.is_some() {
            library.known_file_count += 1;
            self.result.known_file_count += 1;
        }
        add_size(&mut library.known_bytes, size);
        add_size(&mut self.result.known_bytes, size);
        *self.result.codecs.entry(current_codec).or_insert(0) += 1;
        *self.result.resolutions.entry(res.clone()).or_insert(0) += 1;
        if let Some(size) = size.filter(|size| *size > 0) {
            self.result.largest.push(LargeFile {
                id,
                title: movie
                    .get("title")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                size,
                codec: current_codec,
                resolution: res,
                av1_review: matches!(current_codec, Codec::H264 | Codec::H265),
                savings_bytes: None,
            });
            self.result
                .largest
                .sort_by(|a, b| b.size.cmp(&a.size).then(a.id.cmp(&b.id)));
            self.result.largest.truncate(20);
        }
    }

    pub(super) fn finish(mut self) -> Inventory {
        let valid = !self.incomplete
            && self.result.duplicate_count == 0
            && self.result.invalid_identity_count == 0;
        if valid && self.result.file_count == self.result.known_file_count {
            self.result.complete_bytes = self.result.known_bytes;
        }
        for library in self.result.libraries.values_mut() {
            if valid && library.file_count == library.known_file_count {
                library.complete_bytes = library.known_bytes;
            }
        }
        self.result
    }
}

pub(crate) struct SonarrAccumulator {
    inner: Accumulator,
    roots: HashMap<u64, Option<String>>,
}

impl SonarrAccumulator {
    pub(crate) fn new(series: &[Value], roots: &[String]) -> Self {
        let mut acc = Self {
            inner: Accumulator::new(),
            roots: HashMap::new(),
        };
        for item in series {
            let Some(id) = item.get("id").and_then(Value::as_u64).filter(|id| *id > 0) else {
                acc.mark_incomplete();
                continue;
            };
            let root = crate::radarr_catalog::resolve_movie_root(item, roots);
            if acc.roots.insert(id, root).is_some() {
                acc.mark_incomplete();
            }
        }
        acc
    }

    pub(crate) fn mark_incomplete(&mut self) {
        self.inner.incomplete = true;
    }

    pub(crate) fn add(&mut self, file: &Value) {
        let root = file
            .get("seriesId")
            .and_then(Value::as_u64)
            .and_then(|id| self.roots.get(&id))
            .and_then(|value| value.as_deref());
        if root.is_none() {
            self.inner.incomplete = true;
        }
        self.inner.add(&serde_json::json!({
            "id": file.get("id"),
            "size": file.get("size"),
            "quality": file.pointer("/quality/quality/name"),
            "videoCodec": file.pointer("/mediaInfo/videoCodec"),
            "title": file.get("sceneName").or_else(|| file.get("relativePath")),
            "rootFolderPath": root.unwrap_or("Non classés"),
        }));
    }

    pub(crate) fn finish(self) -> Inventory {
        self.inner.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn large_scan_retains_only_twenty_candidates() {
        let mut acc = SonarrAccumulator::new(&[json!({"id":1,"rootFolderPath":"/shows"})], &[]);
        for id in 1..=100_000 {
            acc.add(&json!({"id":id,"seriesId":1,"size":id}));
            assert!(acc.inner.result.largest.len() <= 20);
        }
        let result = acc.finish();
        assert_eq!(result.file_count, 100_000);
        assert_eq!(result.complete_bytes, Some(5_000_050_000));
        assert_eq!(result.largest[0].id, 100_000);
    }
}
