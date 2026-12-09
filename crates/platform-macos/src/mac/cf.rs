//! Ayudas para CoreFoundation.

use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType};

pub fn booleano(v: bool) -> &'static CFBoolean {
    CFBoolean::new(v)
}

/// Diccionario CFString → CFType a partir de pares.
pub fn dic(pares: &[(&CFString, &CFType)]) -> CFRetained<CFDictionary> {
    let claves: Vec<&CFString> = pares.iter().map(|p| p.0).collect();
    let valores: Vec<&CFType> = pares.iter().map(|p| p.1).collect();
    let d = CFDictionary::<CFString, CFType>::from_slices(&claves, &valores);
    // Borrar los tipos genéricos.
    unsafe { CFRetained::cast_unchecked(d) }
}
