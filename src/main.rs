use std::ffi::c_void; // Importér en type til Windows' interne pointere.

type WindowHandle = *mut c_void; // Repræsenterer et Windows-vindues håndtag.

#[link(name = "user32")] // Fortæl linkeren, at funktionen findes i user32.
unsafe extern "system" { // Deklarér en funktion uden for Rust med Windows' kaldemåde.
    fn MessageBoxW(
        owner_window: WindowHandle, // Vinduet, som dialogen eventuelt tilhører.
        message_text: *const u16, // Dialogens tekst, kodet som UTF-16.
        window_title: *const u16, // Dialogens titel, kodet som UTF-16.
        options: u32, // Flag for dialogens knapper og ikon.
    ) -> i32; // Returnerer en kode for den valgte knap.
}

fn main() {
    let message_text: Vec<u16> = "Welcome to Canary!"
        .encode_utf16() // Konvertér teksten til UTF-16, som Windows forventer.
        .chain(std::iter::once(0)) // Tilføj Windows' nul-afslutning.
        .collect(); // Saml tegnene i en vektor, der ejer dataene.

    let window_title: Vec<u16> = "Canary"
        .encode_utf16() // Konvertér titlen til UTF-16.
        .chain(std::iter::once(0)) // Tilføj Windows' nul-afslutning.
        .collect(); // Saml tegnene i en vektor, der ejer dataene.

    unsafe {
        MessageBoxW(
            std::ptr::null_mut(), // Dialogen har ikke et ejer-vindue.
            message_text.as_ptr(), // Send en pointer til dialogteksten.
            window_title.as_ptr(), // Send en pointer til dialogens titel.
            0, // Brug standardknapperne og intet særligt ikon.
        );
    }
}