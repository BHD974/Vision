use super::*;

#[path = "objectives/radarr.rs"]
mod radarr;
#[path = "objectives/sonarr.rs"]
mod sonarr;

/// Validates and normalizes the existing Radarr/Sonarr objective group format.
/// A group may contain at most 12 terms, with up to 20 groups in total.
pub(crate) fn validate_objective_groups(groups: &mut [Vec<String>]) -> Result<(), ApiError> {
    if groups.len() > 20
        || groups.iter().any(|group| {
            group.is_empty()
                || group.len() > 12
                || group
                    .iter()
                    .any(|term| term.trim().is_empty() || term.len() > 128)
        })
    {
        return Err(error(StatusCode::BAD_REQUEST, "Objectifs invalides"));
    }
    for group in groups {
        for term in group {
            *term = term.trim().to_owned();
        }
    }
    Ok(())
}

pub(crate) use radarr::*;
pub(crate) use sonarr::*;

#[cfg(test)]
mod validation_tests {
    use super::*;

    #[test]
    fn objective_groups_preserve_limits_and_trim_terms() {
        let mut groups = vec![vec!["  AV1  ".to_string(), " HDR10+ ".to_string()]];
        validate_objective_groups(&mut groups).unwrap();
        assert_eq!(groups[0], ["AV1", "HDR10+"]);
        for invalid in [
            vec![Vec::<String>::new()],
            vec![vec![" ".to_string()]],
            vec![vec!["x".repeat(129)]],
            vec![vec!["x".to_string(); 13]],
            vec![vec!["x".to_string()]; 21],
        ] {
            let mut invalid = invalid;
            assert!(validate_objective_groups(&mut invalid).is_err());
        }
    }
}
