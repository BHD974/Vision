use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Page {
    page: Option<u64>,
    page_size: Option<usize>,
    total_records: Option<u64>,
    pub(super) records: Vec<Event>,
}

impl Page {
    pub(super) fn end(&self, requested: u64, total: &mut Option<u64>) -> Option<bool> {
        let size = self.page_size.unwrap_or(PAGE_SIZE);
        if size != PAGE_SIZE
            || self.page.is_some_and(|n| n != requested)
            || self.records.len() > size
        {
            return None;
        }
        let Some(count) = self.total_records else {
            *total = None;
            return Some(self.records.len() < size);
        };
        if total.is_some_and(|old| old != count) {
            return None;
        }
        let start = requested.checked_sub(1)?.checked_mul(size as u64)?;
        let remaining = count.checked_sub(start)?;
        if self.records.len() as u64 != remaining.min(size as u64) {
            return None;
        }
        *total = Some(count);
        Some(remaining <= size as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_page_cannot_override_the_provider_total() {
        let page: Page = serde_json::from_value(json!({
            "page":1,"totalRecords":2,"records":[{"id":7}]
        }))
        .unwrap();
        assert_eq!(page.end(1, &mut None), None);
        let last: Page = serde_json::from_value(json!({
            "page":2,"totalRecords":101,"records":[{"id":7}]
        }))
        .unwrap();
        assert_eq!(last.end(1, &mut None), None);
        assert_eq!(last.end(2, &mut Some(102)), None);
        assert_eq!(last.end(2, &mut Some(101)), Some(true));
    }
}
