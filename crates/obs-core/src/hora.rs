//! Textos del reloj: hora local y tiempo en vivo.

/// Hora de un instante en segundos locales (unix + desfase de la zona horaria).
/// 12 horas: «3:45 p. m.»; 24 horas: «15:45».
pub fn hora(segundos_locales: i64, doce: bool) -> String {
    let del_dia = segundos_locales.rem_euclid(86_400);
    let (h, m) = (del_dia / 3600, (del_dia % 3600) / 60);
    if doce {
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        format!("{h12}:{m:02} {}", if h < 12 { "a. m." } else { "p. m." })
    } else {
        format!("{h:02}:{m:02}")
    }
}

/// Tiempo transcurrido: «2:05» o «1:02:33».
pub fn duracion(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horas() {
        assert_eq!(hora(0, true), "12:00 a. m.");
        assert_eq!(hora(15 * 3600 + 45 * 60 + 59, true), "3:45 p. m.");
        assert_eq!(hora(12 * 3600, true), "12:00 p. m.");
        assert_eq!(hora(15 * 3600 + 5 * 60, false), "15:05");
        assert_eq!(hora(-60, false), "23:59");
    }

    #[test]
    fn duraciones() {
        assert_eq!(duracion(0), "0:00");
        assert_eq!(duracion(125_400), "2:05");
        assert_eq!(duracion(3_753_000), "1:02:33");
    }
}
