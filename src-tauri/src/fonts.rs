//! Caption fonts: the system fonts every Mac and Windows PC has, and fonts
//! from Google Fonts (open licenses: OFL, Apache, UFL), downloaded the first
//! time they're used into the app's `fonts/` folder.
//!
//! Also measures text the way libass draws it, so shapes drawn behind or
//! around text (the call to action's pill, the box behind the spoken word)
//! fit it.
//!
//! A Google font is kept as `fonts/<Family>/regular.ttf` and `bold.ttf`, each
//! one static weight. libass only finds such a file by the family name
//! written inside it (e.g. "Montserrat ExtraBold"); asked for "Montserrat" it
//! silently falls back to another font. So captions name the font with
//! `ass_name`, and the render hands libass the file (`render_file`).

use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// File names of each system font: (family, macOS regular, macOS bold,
/// Windows regular, Windows bold). Arial Black and Impact have no bold.
const FILES: &[(&str, &str, &str, &str, &str)] = &[
    ("Arial Black", "Arial Black.ttf", "", "ariblk.ttf", ""),
    ("Impact", "Impact.ttf", "", "impact.ttf", ""),
    ("Arial", "Arial.ttf", "Arial Bold.ttf", "arial.ttf", "arialbd.ttf"),
    ("Verdana", "Verdana.ttf", "Verdana Bold.ttf", "verdana.ttf", "verdanab.ttf"),
    ("Trebuchet MS", "Trebuchet MS.ttf", "Trebuchet MS Bold.ttf", "trebuc.ttf", "trebucbd.ttf"),
    ("Georgia", "Georgia.ttf", "Georgia Bold.ttf", "georgia.ttf", "georgiab.ttf"),
    ("Comic Sans MS", "Comic Sans MS.ttf", "Comic Sans MS Bold.ttf", "comic.ttf", "comicbd.ttf"),
    ("Tahoma", "Tahoma.ttf", "Tahoma Bold.ttf", "tahoma.ttf", "tahomabd.ttf"),
];

/// Fonts that ship with both macOS and Windows.
pub fn system_fonts() -> impl Iterator<Item = &'static str> {
    FILES.iter().map(|f| f.0)
}

/// Google fonts offered in the list, popular for captions; any other can be
/// added by name. All have the accents Spanish needs.
pub const GOOGLE_FONTS: &[&str] = &[
    "Montserrat",
    "Poppins",
    "Inter",
    "Roboto",
    "Bebas Neue",
    "Anton",
    "Oswald",
    "Archivo Black",
    "Bangers",
    "Luckiest Guy",
    "Lilita One",
    "Rubik",
    "Kanit",
    "Titan One",
];

/// Used when a Google font isn't downloaded (offline): always installed.
pub const FALLBACK: &str = "Arial Black";

/// Weights to try, best first. Bold: the heaviest the font has.
const BOLD_WEIGHTS: &[u32] = &[900, 800, 700, 600, 500, 400];
const REGULAR_WEIGHTS: &[u32] = &[400, 500, 300, 600, 700, 800, 900];
const MAX_FONT_BYTES: u64 = 20 * 1024 * 1024;

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Where downloaded fonts go (the app data folder's `fonts/`). Set at startup.
pub fn init(dir: PathBuf) {
    let _ = DIR.set(dir);
}

pub fn is_system(family: &str) -> bool {
    FILES.iter().any(|f| f.0 == family)
}

/// A name that can be a Google Fonts family, and is safe as a folder name.
pub fn valid_name(family: &str) -> bool {
    let f = family.trim();
    !f.is_empty() && f.len() <= 60 && f.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '-')
}

fn system_candidates(family: &str, bold: bool) -> Vec<PathBuf> {
    let Some(&(_, mac, mac_bold, win, win_bold)) = FILES.iter().find(|f| f.0 == family) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    if bold {
        names.push((mac_bold, win_bold));
    }
    names.push((mac, win));
    let mut out = Vec::new();
    for (m, w) in names.into_iter().filter(|(m, _)| !m.is_empty()) {
        out.push(PathBuf::from("/System/Library/Fonts/Supplemental").join(m));
        out.push(PathBuf::from("/Library/Fonts").join(m));
        if let Ok(windir) = std::env::var("WINDIR") {
            out.push(PathBuf::from(windir).join("Fonts").join(w));
        }
    }
    out
}

fn google_path(family: &str, bold: bool) -> Option<PathBuf> {
    valid_name(family).then(|| DIR.get().map(|d| d.join(family.trim()).join(if bold { "bold.ttf" } else { "regular.ttf" })))?
}

/// The downloaded file for a Google font: the weight asked for, else the
/// other one.
fn google_local(family: &str, bold: bool) -> Option<PathBuf> {
    [bold, !bold].into_iter().filter_map(|b| google_path(family, b)).find(|p| p.is_file())
}

/// The file the captions will be drawn with: the font's, or the fallback's
/// when a Google font isn't downloaded.
fn file_for(family: &str, bold: bool) -> Option<PathBuf> {
    if is_system(family) {
        return system_candidates(family, bold).into_iter().find(|p| p.is_file());
    }
    google_local(family, bold).or_else(|| file_for(FALLBACK, false))
}

/// A Google font file to give libass (`fontsdir`); None for system fonts,
/// which libass finds itself.
pub fn render_file(family: &str, bold: bool) -> Option<PathBuf> {
    (!is_system(family)).then(|| google_local(family, bold))?
}

/// The font name and bold flag for the ASS style. A Google file is one fixed
/// weight, named inside the file; asking libass for bold on top of it would
/// thicken it artificially.
pub fn ass_name(family: &str, bold: bool) -> (String, bool) {
    if is_system(family) {
        return (family.to_string(), bold);
    }
    match google_local(family, bold).and_then(|p| internal_name(&p)) {
        Some(name) => (name, false),
        None => (FALLBACK.to_string(), false),
    }
}

/// The family name written in a font file (name ID 1), as libass knows it.
fn internal_name(path: &Path) -> Option<String> {
    let data = fs::read(path).ok()?;
    let face = ttf_parser::Face::parse(&data, 0).ok()?;
    face.names()
        .into_iter()
        .filter(|n| n.name_id == ttf_parser::name_id::FAMILY)
        .find_map(|n| n.to_string())
}

/// The font file's bytes, read once per file.
fn data(family: &str, bold: bool) -> Option<&'static [u8]> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, &'static [u8]>>> = OnceLock::new();
    let path = file_for(family, bold)?;
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
    if let Some(d) = cache.get(&path) {
        return Some(d);
    }
    let bytes = fs::read(&path).ok()?;
    // Kept for the life of the app: a handful of fonts, read once.
    let d: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    cache.insert(path, d);
    Some(d)
}

/// libass sizes a font by its full ascent + descent (Windows metrics), not
/// its em; in font units.
fn libass_height(face: &ttf_parser::Face) -> f64 {
    face.tables()
        .os2
        // ttf-parser reports the descent as a negative number.
        .map(|t| t.windows_ascender() as f64 + (t.windows_descender() as f64).abs())
        .filter(|h| *h > 0.0)
        .unwrap_or(face.units_per_em() as f64)
}

/// Width in clip pixels of `text` at ASS font size `fs`. Emoji are
/// measured with the emoji font they're drawn in (`emoji.rs`), or count for
/// nothing when it isn't here, since they're left out then.
pub fn text_width(family: &str, bold: bool, text: &str, fs: f64) -> f64 {
    if !crate::emoji::has(text) || family == crate::emoji::FAMILY {
        return plain_width(family, bold, text, fs);
    }
    let (emoji, letters): (String, String) = text.chars().partition(|c| crate::emoji::is_emoji(*c));
    let emoji_w = if crate::emoji::file().is_some() { plain_width(crate::emoji::FAMILY, false, &emoji, fs) } else { 0.0 };
    plain_width(family, bold, &letters, fs) + emoji_w
}

fn plain_width(family: &str, bold: bool, text: &str, fs: f64) -> f64 {
    if let Some(face) = data(family, bold).and_then(|d| ttf_parser::Face::parse(d, 0).ok()) {
        let fallback = face.units_per_em() as f64 * 0.7;
        let units: f64 = text
            .chars()
            .map(|c| {
                face.glyph_index(c)
                    .and_then(|g| face.glyph_hor_advance(g))
                    .map(|a| a as f64)
                    .unwrap_or(fallback)
            })
            .sum();
        return units * fs / libass_height(&face);
    }
    // No font file: an average Arial Black advance.
    text.chars().count() as f64 * fs * 0.56
}

/// A caption font, for the font list and the preview.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FontInfo {
    /// The family as Google Fonts writes it, or the system font's name.
    pub family: String,
    pub google: bool,
    /// Downloaded (always true for system fonts).
    pub ready: bool,
    /// The downloaded file for the weight asked for (Google fonts), for the
    /// preview to load.
    pub file: Option<String>,
    /// em ÷ the height libass sizes the font by, so the preview's CSS size
    /// matches the render.
    pub em: Option<f64>,
}

fn info(family: &str, bold: bool) -> FontInfo {
    let google = !is_system(family);
    let file = if google { google_local(family, bold) } else { None };
    let em = data(family, bold)
        .filter(|_| !google || file.is_some())
        .and_then(|d| ttf_parser::Face::parse(d, 0).ok())
        .map(|f| f.units_per_em() as f64 / libass_height(&f));
    FontInfo {
        family: family.to_string(),
        google,
        ready: !google || file.is_some(),
        file: file.map(|p| p.to_string_lossy().into_owned()),
        em,
    }
}

/// Every font to offer: system fonts, the Google list, and any other Google
/// font downloaded before.
pub fn list() -> Vec<FontInfo> {
    let mut names: Vec<String> = system_fonts().chain(GOOGLE_FONTS.iter().copied()).map(String::from).collect();
    if let Some(Ok(entries)) = DIR.get().map(fs::read_dir) {
        let mut extra: Vec<String> = entries
            .flatten()
            .filter(|e| e.path().join("regular.ttf").is_file() || e.path().join("bold.ttf").is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| valid_name(n) && !names.contains(n))
            .collect();
        extra.sort();
        names.extend(extra);
    }
    names.iter().map(|n| info(n, false)).collect()
}

/// The font, downloading a Google font's weight if it isn't here yet.
/// `family` may be typed loosely ("bebas neue"); the result has Google's
/// spelling.
pub fn get(family: &str, bold: bool) -> Result<FontInfo, String> {
    let family = family.trim();
    if is_system(family) {
        return Ok(info(family, bold));
    }
    if !valid_name(family) {
        return Err(tr!("\"{family}\" isn't a font name: letters, numbers, spaces and dashes only.", "\"{family}\" no es un nombre de fuente: solo letras, números, espacios y guiones."));
    }
    if google_path(family, bold).is_some_and(|p| p.is_file()) {
        return Ok(info(family, bold));
    }
    let name = download(family, bold)?;
    Ok(info(&name, bold))
}

fn http() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        // Without a browser's user agent, Google serves TrueType (libass
        // can't read the WOFF2 browsers get).
        .user_agent("CutStream")
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())
}

/// The family's CSS from Google Fonts at `weight`, or None if Google has no
/// such family or weight.
fn css(client: &reqwest::blocking::Client, family: &str, weight: Option<u32>) -> Result<Option<String>, String> {
    let mut url = format!("https://fonts.googleapis.com/css2?family={}", family.replace(' ', "+"));
    if let Some(w) = weight {
        url += &format!(":wght@{w}");
    }
    let res = client.get(&url).send().map_err(|_| tr!("Couldn't reach Google Fonts. Check the internet connection.", "No se pudo conectar con Google Fonts. Revisa la conexión a internet."))?;
    if res.status() == reqwest::StatusCode::BAD_REQUEST {
        return Ok(None);
    }
    let res = res.error_for_status().map_err(|e| format!("Google Fonts: {e}"))?;
    res.text().map(Some).map_err(|e| e.to_string())
}

/// The value after `key` up to `end` in Google's CSS.
fn css_value<'a>(css: &'a str, key: &str, end: char) -> Option<&'a str> {
    let rest = &css[css.find(key)? + key.len()..];
    Some(rest[..rest.find(end)?].trim_matches(['\'', '"', ' ']))
}

/// "bebas neue" → "Bebas Neue".
fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Downloads one weight of a Google font; returns Google's spelling of it.
fn download(family: &str, bold: bool) -> Result<String, String> {
    let dir = DIR.get().ok_or_else(|| tr!("The fonts folder isn't set up.", "La carpeta de fuentes no está configurada."))?;
    let client = http()?;
    // The name as typed, then capitalized like Google's names.
    let mut tries = vec![family.split_whitespace().collect::<Vec<_>>().join(" ")];
    let titled = title_case(&tries[0]);
    if titled != tries[0] {
        tries.push(titled);
    }
    let mut found = None;
    for name in tries {
        if css(&client, &name, None)?.is_some() {
            found = Some(name);
            break;
        }
    }
    let name = found.ok_or_else(|| tr!("Google Fonts has no font called \"{family}\". Check the spelling on fonts.google.com.", "Google Fonts no tiene una fuente llamada \"{family}\". Revisa cómo se escribe en fonts.google.com."))?;
    let weights = if bold { BOLD_WEIGHTS } else { REGULAR_WEIGHTS };
    for &w in weights {
        let Some(css) = css(&client, &name, Some(w))? else { continue };
        let google_name = css_value(&css, "font-family:", ';').unwrap_or(&name).to_string();
        let url = css_value(&css, "url(", ')').ok_or_else(|| tr!("Google Fonts sent no font file.", "Google Fonts no envió ningún archivo de fuente."))?;
        let mut bytes = Vec::new();
        client
            .get(url)
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| tr!("Couldn't download the font: {e}", "No se pudo descargar la fuente: {e}"))?
            .take(MAX_FONT_BYTES)
            .read_to_end(&mut bytes)
            .map_err(|e| tr!("Couldn't download the font: {e}", "No se pudo descargar la fuente: {e}"))?;
        if ttf_parser::Face::parse(&bytes, 0).is_err() {
            return Err(tr!("Google Fonts sent a file that isn't a font.", "Google Fonts envió un archivo que no es una fuente."));
        }
        if !valid_name(&google_name) {
            return Err(tr!("Unexpected font name from Google Fonts: {google_name}", "Google Fonts envió un nombre de fuente inesperado: {google_name}"));
        }
        let path = google_path(&google_name, bold).ok_or_else(|| tr!("The fonts folder isn't set up.", "La carpeta de fuentes no está configurada."))?;
        let folder = dir.join(&google_name);
        fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        // Written whole, then renamed: an interrupted download leaves no
        // broken font behind.
        let tmp = path.with_extension("part");
        fs::write(&tmp, &bytes).and_then(|_| fs::rename(&tmp, &path)).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            tr!("Couldn't save the font: {e}", "No se pudo guardar la fuente: {e}")
        })?;
        return Ok(google_name);
    }
    Err(tr!("Google Fonts has no usable weight of \"{name}\".", "Google Fonts no tiene un grosor utilizable de \"{name}\"."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_with_the_right_font_file() {
        let a = text_width("Arial", false, "HELLO", 86.0);
        assert!(a > 100.0, "{a}");
        assert!(text_width("Arial", false, "HELLO HELLO", 86.0) > a * 1.9);
        // The bold file is used when asked for.
        assert!(text_width("Arial", true, "HELLO", 86.0) > a * 1.02);
        // Fonts without a bold measure as regular.
        assert_eq!(text_width("Impact", true, "HELLO", 86.0), text_width("Impact", false, "HELLO", 86.0));
    }

    #[test]
    fn names_and_fallbacks() {
        assert!(valid_name("Bebas Neue") && valid_name("M PLUS 1p") && valid_name("Noto Sans-JP"));
        assert!(!valid_name("") && !valid_name("../x") && !valid_name("a/b") && !valid_name(&"x".repeat(61)));
        assert_eq!(title_case("bebas neue"), "Bebas Neue");
        assert_eq!(css_value("font-family: 'Montserrat';\n src: url(https://x/a.ttf) f", "font-family:", ';'), Some("Montserrat"));
        assert_eq!(css_value("src: url(https://x/a.ttf) f", "url(", ')'), Some("https://x/a.ttf"));
        // A Google font that isn't downloaded draws, and measures, as the fallback.
        assert_eq!(ass_name("Some Font Not Here", true), (FALLBACK.to_string(), false));
        assert_eq!(text_width("Some Font Not Here", true, "HI", 86.0), text_width(FALLBACK, false, "HI", 86.0));
        assert_eq!(ass_name("Arial", true), ("Arial".to_string(), true));
    }

    /// Downloads from Google Fonts: `cargo test google -- --ignored`.
    #[test]
    #[ignore]
    fn google_download() {
        let dir = std::env::temp_dir().join(format!("cutstream-fonts-{}", std::process::id()));
        init(dir.clone());
        let f = get("bebas neue", true).unwrap();
        assert_eq!(f.family, "Bebas Neue");
        // Bebas Neue has one weight: asked for bold, it's the regular.
        assert!(f.ready && f.file.is_some() && f.em.is_some(), "{f:?}");
        let m = get("Montserrat", true).unwrap();
        let (name, bold) = ass_name("Montserrat", true);
        assert!(name.starts_with("Montserrat ") && !bold, "{name}");
        assert!(m.file.unwrap().ends_with("bold.ttf"));
        assert!(get("Not A Real Font Zzz", false).unwrap_err().contains("no font called"));
        assert!(list().iter().any(|f| f.family == "Bebas Neue" && f.ready));
        let _ = fs::remove_dir_all(dir);
    }
}
