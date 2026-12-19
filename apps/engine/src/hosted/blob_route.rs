//! Versioned derived identities; an origin is routing information, never authority.
use super::{
    error::{ApiError, ApiResult},
    mime_parts,
};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Origin {
    Email(Uuid),
    Upload(Uuid),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Route {
    pub origin: Origin,
    pub paths: Vec<String>,
}
impl Route {
    pub fn email(id: Uuid) -> Self {
        Self {
            origin: Origin::Email(id),
            paths: Vec::new(),
        }
    }
    pub fn parse(blob: &str) -> ApiResult<Self> {
        let missing = ApiError::not_found;
        if blob.len() > 255 {
            return Err(missing());
        }
        for (prefix, upload) in [("e_", false), ("u_", true)] {
            if let Some(id) = blob.strip_prefix(prefix) {
                let id = canonical_uuid(id)?;
                return Ok(Self {
                    origin: if upload {
                        Origin::Upload(id)
                    } else {
                        Origin::Email(id)
                    },
                    paths: Vec::new(),
                });
            }
        }
        if blob.starts_with("p_") {
            let (id, path) = mime_parts::parse_blob(blob)?;
            return Ok(Self {
                origin: Origin::Email(id),
                paths: vec![path],
            });
        }
        let mut pieces = blob.strip_prefix("d1_").ok_or_else(missing)?.splitn(3, '_');
        let kind = pieces.next().ok_or_else(missing)?;
        let id = canonical_uuid(pieces.next().ok_or_else(missing)?)?;
        let origin = match kind {
            "e" => Origin::Email(id),
            "u" => Origin::Upload(id),
            _ => return Err(missing()),
        };
        let paths = pieces
            .next()
            .ok_or_else(missing)?
            .split("_m_")
            .map(|p| p.replace('_', "."))
            .collect::<Vec<_>>();
        let route = Self { origin, paths };
        route.validate()?;
        if matches!(route.origin, Origin::Email(_)) && route.paths.len() < 2 {
            return Err(missing());
        }
        if route.encode() != blob {
            return Err(missing());
        }
        Ok(route)
    }
    fn validate(&self) -> ApiResult<()> {
        let mut count = 0usize;
        if self.paths.len() > 9 {
            return Err(ApiError::not_found());
        }
        for path in &self.paths {
            let segments = path.split('.').collect::<Vec<_>>();
            count += segments.len();
            if segments.first() != Some(&"1")
                || segments.iter().any(|s| {
                    s.parse::<u16>()
                        .ok()
                        .is_none_or(|n| n == 0 || n > 512 || n.to_string() != *s)
                })
            {
                return Err(ApiError::not_found());
            }
        }
        if self.paths.is_empty() || count > 31 || self.encode().len() > 255 {
            return Err(ApiError::not_found());
        }
        Ok(())
    }
    pub fn encode(&self) -> String {
        let (kind, id) = match self.origin {
            Origin::Email(id) => ("e", id),
            Origin::Upload(id) => ("u", id),
        };
        match self.paths.as_slice() {
            [] => format!("{kind}_{id}"),
            [path] if kind == "e" => mime_parts::blob_id(id, path),
            paths => format!(
                "d1_{kind}_{id}_{}",
                paths
                    .iter()
                    .map(|p| p.replace('.', "_"))
                    .collect::<Vec<_>>()
                    .join("_m_")
            ),
        }
    }
    pub fn descendant(&self, path: &str) -> ApiResult<String> {
        let mut route = self.clone();
        route.paths.push(path.to_owned());
        route.validate().map_err(|_| ApiError {
            status: 400,
            code: "invalidData",
        })?;
        Ok(route.encode())
    }
}
fn canonical_uuid(raw: &str) -> ApiResult<Uuid> {
    let id = Uuid::parse_str(raw).map_err(|_| ApiError::not_found())?;
    if id.to_string() != raw {
        return Err(ApiError::not_found());
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_old_parts_and_tracks_explicit_boundaries() {
        let id = Uuid::new_v4();
        let outer = Route::email(id);
        let part = outer.descendant("1.2").unwrap();
        assert_eq!(part, format!("p_{id}_1_2"));
        let nested = Route::parse(&part).unwrap().descendant("1.3").unwrap();
        assert_eq!(nested, format!("d1_e_{id}_1_2_m_1_3"));
        assert_eq!(Route::parse(&nested).unwrap().encode(), nested);
        let upload = Route::parse(&format!("u_{id}"))
            .unwrap()
            .descendant("1.2")
            .unwrap();
        assert_eq!(upload, format!("d1_u_{id}_1_2"));
        for tail in [
            "", "1_m_", "1_m__m_1", "1_m_2", "1_m_01", "1_0_m_1", "1_m_513", "1_m_1_00",
        ] {
            assert!(
                Route::parse(&format!("d1_e_{id}_{tail}")).is_err(),
                "{tail}"
            );
        }
        assert!(Route::parse(&format!("d1_e_{id}_1")).is_err());
        assert!(Route::parse(&format!("u_{}", id.simple())).is_err());
        let maximum = format!("d1_u_{id}_{}", ["1"; 9].join("_m_"));
        assert!(Route::parse(&maximum).is_ok());
        assert!(Route::parse(&(maximum + "_m_1")).is_err());
        let deep = format!("p_{id}_{}", ["1"; 31].join("_"));
        assert!(Route::parse(&deep).is_ok());
        assert!(Route::parse(&deep).unwrap().descendant("1").is_err());
    }
}
