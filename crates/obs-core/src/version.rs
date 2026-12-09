use std::fmt;

/// Versión `0.<etapa>.<build>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub mayor: u32,
    pub etapa: u32,
    pub build: u32,
}

impl Version {
    /// Lee "a.b.c" (ignora sufijos como "-beta" o "+meta").
    pub fn parse(texto: &str) -> Option<Self> {
        let base = texto.trim().trim_start_matches('v');
        let base = base.split(['-', '+']).next()?;
        let mut partes = base.split('.');
        let v = Version {
            mayor: partes.next()?.parse().ok()?,
            etapa: partes.next()?.parse().ok()?,
            build: partes.next()?.parse().ok()?,
        };
        if partes.next().is_some() {
            return None;
        }
        Some(v)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.mayor, self.etapa, self.build)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsea_y_muestra() {
        let v = Version::parse("0.0.17").unwrap();
        assert_eq!(
            v,
            Version {
                mayor: 0,
                etapa: 0,
                build: 17
            }
        );
        assert_eq!(v.to_string(), "0.0.17");
    }

    #[test]
    fn acepta_prefijo_y_sufijo() {
        assert_eq!(Version::parse("v0.1.2-beta").unwrap().build, 2);
    }

    #[test]
    fn rechaza_basura() {
        assert!(Version::parse("").is_none());
        assert!(Version::parse("1.2").is_none());
        assert!(Version::parse("1.2.3.4").is_none());
        assert!(Version::parse("a.b.c").is_none());
    }

    #[test]
    fn cada_build_es_mayor() {
        assert!(Version::parse("0.0.10").unwrap() > Version::parse("0.0.9").unwrap());
    }
}
