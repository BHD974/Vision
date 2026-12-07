// ICO metadata and PNG validation for the user-provided 256px favicon.
pub(super) fn assert_high_resolution_ico(favicon_bytes: &[u8]) {
    assert!(
        (23..256_000).contains(&favicon_bytes.len()),
        "ICO size must be bounded"
    );
    assert!(favicon_bytes.starts_with(&[0, 0, 1, 0]));
    let count = u16::from_le_bytes([favicon_bytes[4], favicon_bytes[5]]) as usize;
    assert!(
        count > 0 && 6 + count * 16 <= favicon_bytes.len(),
        "Invalid ICO directory"
    );
    let mut high_resolution = false;
    for i in 0..count {
        let entry = 6 + 16 * i;
        let width = if favicon_bytes[entry] == 0 {
            256
        } else {
            favicon_bytes[entry] as usize
        };
        let height = if favicon_bytes[entry + 1] == 0 {
            256
        } else {
            favicon_bytes[entry + 1] as usize
        };
        let size =
            u32::from_le_bytes(favicon_bytes[entry + 8..entry + 12].try_into().unwrap()) as usize;
        let offset =
            u32::from_le_bytes(favicon_bytes[entry + 12..entry + 16].try_into().unwrap()) as usize;
        assert!(
            size >= 24 && offset <= favicon_bytes.len() && size <= favicon_bytes.len() - offset,
            "ICO entry exceeds payload"
        );
        let png = &favicon_bytes[offset..offset + size];
        assert!(
            png.starts_with(b"\x89PNG\r\n\x1a\n"),
            "Expected PNG-backed ICO entry"
        );
        let png_width = u32::from_be_bytes(png[16..20].try_into().unwrap()) as usize;
        let png_height = u32::from_be_bytes(png[20..24].try_into().unwrap()) as usize;
        assert_eq!((png_width, png_height), (width, height));
        high_resolution |= width == 256 && height == 256;
    }
    assert!(high_resolution, "Expected approved 256px favicon");
}
