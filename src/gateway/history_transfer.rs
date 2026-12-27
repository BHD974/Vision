use super::*;

pub(super) fn validate(args: &Args) -> Option<()> {
    if let Some(key) = &args.transfer_ref {
        if args.movie_id.is_none() && args.episode_id.is_none() {
            return None;
        }
        let valid = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        if key.len() != 64 || !key.bytes().all(valid) {
            return None;
        }
    }
    Some(())
}
