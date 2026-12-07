//! File and EXIF metadata for the info panel.

use exif::{In, Tag};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use tuilibr::frame;
use tuilibr::pictures::decode;
#[cfg(feature = "jxl")]
use tuilibr::pictures::decode::Route;

/// An empty label marks a section heading.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ImageInfo {
    pub(crate) rows: Vec<(String, String)>,
}

impl ImageInfo {
    /// The pane before the read ends, and after a read that failed.
    pub(crate) fn name_only(path: &Path) -> Self {
        Self {
            rows: vec![(
                "Name".to_owned(),
                path.file_name()
                    .map_or_default(|name| name.to_string_lossy().into_owned()),
            )],
        }
    }
}

pub(crate) fn load(path: &Path) -> ImageInfo {
    let mut rows: Vec<(String, String)> = Vec::new();

    rows.push((String::new(), "File".to_owned()));
    rows.push((
        "Name".to_owned(),
        path.file_name()
            .map_or_default(|n| n.to_string_lossy().into_owned()),
    ));
    if let Some(parent) = path.parent() {
        // A relative `a.jpg` has the parent `""`, which cannot canonicalize.
        let parent = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        let folder = crate::scanner::canonicalize_or_self(parent);
        rows.push(("Folder".to_owned(), folder.display().to_string()));
    }
    if let Ok(metadata) = std::fs::metadata(path) {
        rows.push(("Size".to_owned(), frame::byte_size(metadata.len())));
        if let Ok(modified) = metadata.modified()
            && let Some(text) = crate::file_meta::format_local(modified, "%Y-%m-%d %H:%M:%S")
        {
            rows.push(("Modified".to_owned(), text));
        }
    }
    if let Some((w, h)) = decode::dimensions(path) {
        rows.push((
            "Dimensions".to_owned(),
            format!("{w} x {h} ({})", megapixels(w, h)),
        ));
    }
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        rows.push(("Format".to_owned(), ext.to_ascii_uppercase()));
    }

    let exif_rows = exif_rows(path);
    if !exif_rows.is_empty() {
        rows.push((String::new(), "EXIF".to_owned()));
        rows.extend(exif_rows);
    }

    ImageInfo { rows }
}

pub(crate) fn megapixels(w: u32, h: u32) -> String {
    let mp = (f64::from(w) * f64::from(h)) / 1_000_000.0;
    if mp >= 10.0 {
        format!("{mp:.0} MP")
    } else {
        format!("{mp:.1} MP")
    }
}

fn exif_rows(path: &Path) -> Vec<(String, String)> {
    let Some(exif) = read_exif(path) else {
        return Vec::new();
    };
    let mut rows = Vec::new();

    let value = |tag: Tag| -> Option<String> {
        exif.get_field(tag, In::PRIMARY).map(|field| {
            field
                .display_value()
                .with_unit(&exif)
                .to_string()
                .trim_matches('"')
                .trim()
                .to_owned()
        })
    };

    let make = value(Tag::Make);
    let model = value(Tag::Model);
    let camera = match (make, model) {
        (Some(make), Some(model)) if repeats_brand(&make, &model) => model,
        (Some(make), Some(model)) => format!("{make} {model}"),
        (Some(make), None) => make,
        (None, Some(model)) => model,
        (None, None) => String::new(),
    };
    if !camera.is_empty() {
        rows.push(("Camera".to_owned(), camera));
    }
    if let Some(lens) = value(Tag::LensModel) {
        rows.push(("Lens".to_owned(), lens));
    }
    if let Some(taken) = taken_at(&exif) {
        rows.push((
            "Taken".to_owned(),
            taken.strftime("%Y-%m-%d %H:%M:%S").to_string(),
        ));
    }
    if let Some(exposure) = value(Tag::ExposureTime) {
        rows.push(("Exposure".to_owned(), exposure));
    }
    if let Some(aperture) = value(Tag::FNumber) {
        rows.push(("Aperture".to_owned(), aperture));
    }
    if let Some(iso) = value(Tag::PhotographicSensitivity) {
        rows.push(("ISO".to_owned(), iso));
    }
    let focal = value(Tag::FocalLength);
    let focal_35 = value(Tag::FocalLengthIn35mmFilm);
    match (focal, focal_35) {
        (Some(f), Some(f35)) => rows.push(("Focal length".to_owned(), format!("{f} ({f35} eq.)"))),
        (Some(f), None) => rows.push(("Focal length".to_owned(), f)),
        (None, Some(f35)) => rows.push(("Focal length".to_owned(), format!("{f35} eq."))),
        (None, None) => {}
    }
    if let Some(flash) = value(Tag::Flash) {
        rows.push(("Flash".to_owned(), flash));
    }
    if let Some(orientation) = value(Tag::Orientation) {
        rows.push(("Orientation".to_owned(), orientation));
    }
    if let Some(gps) = gps_coordinates(&exif) {
        rows.push(("GPS".to_owned(), gps));
    }
    if let Some(software) = value(Tag::Software) {
        rows.push(("Software".to_owned(), software));
    }
    if let Some(description) = value(Tag::ImageDescription)
        && !description.is_empty()
    {
        rows.push(("Description".to_owned(), description));
    }
    rows
}

/// True when the model names the brand of the make: "NIKON CORPORATION" and "NIKON D850".
fn repeats_brand(make: &str, model: &str) -> bool {
    let brand = make.split_whitespace().next().unwrap_or_default();
    model
        .get(..brand.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(brand))
}

/// `DateTimeOriginal`, else `DateTime`, as `YYYY-MM-DD HH:MM`.
pub(crate) fn date_taken(path: &Path) -> Option<String> {
    let date = taken_at(&read_exif(path)?)?;
    Some(date.strftime("%Y-%m-%d %H:%M").to_string())
}

/// The status row and the info pane show the same checked date.
fn taken_at(exif: &exif::Exif) -> Option<jiff::civil::DateTime> {
    let field = exif
        .get_field(Tag::DateTimeOriginal, In::PRIMARY)
        .or_else(|| exif.get_field(Tag::DateTime, In::PRIMARY))?;
    let exif::Value::Ascii(values) = &field.value else {
        return None;
    };
    let date = exif::DateTime::from_ascii(values.first()?).ok()?;
    // `from_ascii` accepts the zero date of an unset camera clock and month 13. jiff refuses both.
    jiff::civil::DateTime::new(
        i16::try_from(date.year).ok()?,
        i8::try_from(date.month).ok()?,
        i8::try_from(date.day).ok()?,
        i8::try_from(date.hour).ok()?,
        i8::try_from(date.minute).ok()?,
        // jiff has no leap second, so `:60` shows as `:59`.
        i8::try_from(date.second.min(59)).ok()?,
        0,
    )
    .ok()
}

/// The cap of the decoders of tuilibr for a whole-file read.
const MAX_EXIF_FILE_BYTES: u64 = 512 * 1024 * 1024;

/// True for the byte order marks of TIFF, `II*` or `MM*`.
fn starts_like_tiff(file: &File) -> bool {
    let mut head = [0; 4];
    // A read at an offset keeps the file position for the EXIF reader.
    std::os::unix::fs::FileExt::read_exact_at(file, &mut head, 0).is_ok()
        && matches!(head, [b'I', b'I', 42, 0] | [b'M', b'M', 0, 42])
}

/// JPEG, TIFF (with the TIFF-based RAW formats), HEIF, PNG, WebP and JPEG XL.
fn read_exif(path: &Path) -> Option<exif::Exif> {
    #[cfg(feature = "jxl")]
    if Route::for_path(path) == Route::Jxl {
        return exif::Reader::new().read_raw(decode::jxl::exif(path)?).ok();
    }
    let file = File::open(path).ok()?;
    // kamadak-exif reads a whole TIFF-based file (TIFF and most RAW formats) into memory.
    if file.metadata().ok()?.len() > MAX_EXIF_FILE_BYTES && starts_like_tiff(&file) {
        return None;
    }
    exif::Reader::new()
        .read_from_container(&mut BufReader::new(file))
        .ok()
}

fn gps_coordinates(exif: &exif::Exif) -> Option<String> {
    let lat = gps_decimal(exif, Tag::GPSLatitude, Tag::GPSLatitudeRef, 'S')?;
    let lon = gps_decimal(exif, Tag::GPSLongitude, Tag::GPSLongitudeRef, 'W')?;
    Some(format!("{lat:.5}, {lon:.5}"))
}

fn gps_decimal(exif: &exif::Exif, tag: Tag, ref_tag: Tag, negative_ref: char) -> Option<f64> {
    let field = exif.get_field(tag, In::PRIMARY)?;
    let exif::Value::Rational(parts) = &field.value else {
        return None;
    };
    if parts.len() < 3 {
        return None;
    }
    let degrees = parts[0].to_f64();
    let minutes = parts[1].to_f64();
    let seconds = parts[2].to_f64();
    let mut decimal = degrees + minutes / 60.0 + seconds / 3600.0;
    // A rational `0/0` gives NaN.
    if !decimal.is_finite() {
        return None;
    }
    let reference = exif
        .get_field(ref_tag, In::PRIMARY)
        .map_or_default(|f| f.display_value().to_string());
    if reference.starts_with(negative_ref) {
        decimal = -decimal;
    }
    Some(decimal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use exif::experimental::Writer;
    use exif::{Field, Rational, Value};
    use image::{ExtendedColorType, ImageEncoder};

    fn field(tag: Tag, value: Value) -> Field {
        Field {
            tag,
            ifd_num: In::PRIMARY,
            value,
        }
    }

    fn ascii(tag: Tag, text: &str) -> Field {
        field(tag, Value::Ascii(vec![text.as_bytes().to_vec()]))
    }

    fn short(tag: Tag, number: u16) -> Field {
        field(tag, Value::Short(vec![number]))
    }

    fn rational(tag: Tag, parts: &[(u32, u32)]) -> Field {
        let parts = parts
            .iter()
            .map(|&(num, denom)| Rational { num, denom })
            .collect();
        field(tag, Value::Rational(parts))
    }

    /// The little-endian TIFF block of an EXIF segment.
    fn exif_block(fields: &[Field]) -> Vec<u8> {
        let mut writer = Writer::new();
        for field in fields {
            writer.push_field(field);
        }
        let mut out = std::io::Cursor::new(Vec::new());
        writer.write(&mut out, true).unwrap();
        out.into_inner()
    }

    /// A black 16x8 JPEG with `fields` as EXIF.
    fn jpeg_with_exif(path: &Path, fields: &[Field]) {
        let file = File::create(path).unwrap();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 90);
        encoder.set_exif_metadata(exif_block(fields)).unwrap();
        encoder
            .write_image(&[0; 16 * 8 * 3], 16, 8, ExtendedColorType::Rgb8)
            .unwrap();
    }

    fn exif_rows_for(fields: &[Field]) -> Vec<(String, String)> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        jpeg_with_exif(&path, fields);
        exif_rows(&path)
    }

    fn row<'a>(rows: &'a [(String, String)], label: &str) -> Option<&'a str> {
        rows.iter()
            .find(|(candidate, _)| candidate == label)
            .map(|(_, value)| value.as_str())
    }

    /// The date of the shot wins over the date of the file change. A date that is no text or no
    /// date gives no date.
    #[test]
    fn date_taken_prefers_original() {
        let dir = tempfile::tempdir().unwrap();
        let date_of = |name: &str, fields: &[Field]| {
            let path = dir.path().join(name);
            jpeg_with_exif(&path, fields);
            date_taken(&path)
        };
        let changed = ascii(Tag::DateTime, "2024:05:06 07:08:09");
        let original = ascii(Tag::DateTimeOriginal, "2023:01:02 03:04:05");
        assert_eq!(
            date_of("both.jpg", &[changed.clone(), original]).as_deref(),
            Some("2023-01-02 03:04")
        );
        assert_eq!(
            date_of("changed.jpg", &[changed]).as_deref(),
            Some("2024-05-06 07:08")
        );
        assert_eq!(date_of("not-text.jpg", &[short(Tag::DateTime, 2024)]), None);
        assert_eq!(
            date_of("not-a-date.jpg", &[ascii(Tag::DateTime, "yesterday")]),
            None
        );
        assert_eq!(date_of("none.jpg", &[short(Tag::Orientation, 1)]), None);
        let zero = ascii(Tag::DateTime, "0000:00:00 00:00:00");
        assert_eq!(date_of("zero.jpg", &[zero]), None, "an unset camera clock");
        let month = ascii(Tag::DateTime, "2024:13:45 25:61:00");
        assert_eq!(date_of("month.jpg", &[month]), None);
        let leap = ascii(Tag::DateTime, "2016:12:31 23:59:60");
        assert_eq!(
            date_of("leap.jpg", &[leap]).as_deref(),
            Some("2016-12-31 23:59"),
            "a leap second"
        );
    }

    #[test]
    fn megapixels_drop_decimal_from_ten() {
        assert_eq!(megapixels(1920, 1080), "2.1 MP");
        assert_eq!(megapixels(4000, 3000), "12 MP");
        assert_eq!(megapixels(16, 8), "0.0 MP");
    }

    #[test]
    fn missing_file_has_name_folder_format() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing").join("gone.jpeg");
        let info = load(&path);
        let labels: Vec<&str> = info.rows.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(labels, ["", "Name", "Folder", "Format"]);
        assert_eq!(row(&info.rows, ""), Some("File"));
        assert_eq!(row(&info.rows, "Name"), Some("gone.jpeg"));
        assert_eq!(row(&info.rows, "Format"), Some("JPEG"));
    }

    #[test]
    fn jpeg_has_file_and_exif_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        jpeg_with_exif(
            &path,
            &[
                ascii(Tag::Make, "Canon"),
                ascii(Tag::Model, "Canon EOS R5"),
                ascii(Tag::LensModel, "RF 50mm"),
                ascii(Tag::DateTimeOriginal, "2024:05:01 10:20:30"),
                rational(Tag::ExposureTime, &[(1, 250)]),
                rational(Tag::FNumber, &[(28, 10)]),
                short(Tag::PhotographicSensitivity, 400),
                rational(Tag::FocalLength, &[(50, 1)]),
                short(Tag::FocalLengthIn35mmFilm, 75),
                short(Tag::Flash, 0),
                short(Tag::Orientation, 1),
                rational(Tag::GPSLatitude, &[(52, 1), (30, 1), (0, 1)]),
                ascii(Tag::GPSLatitudeRef, "N"),
                rational(Tag::GPSLongitude, &[(13, 1), (24, 1), (0, 1)]),
                ascii(Tag::GPSLongitudeRef, "W"),
                ascii(Tag::Software, "phewr test"),
                ascii(Tag::ImageDescription, "A test photo"),
            ],
        );
        let info = load(&path);
        let size = std::fs::metadata(&path).unwrap().len();
        let rows = &info.rows;

        assert_eq!(row(rows, "Name"), Some("photo.jpg"));
        assert_eq!(row(rows, "Size"), Some(frame::byte_size(size).as_str()));
        assert!(row(rows, "Modified").is_some());
        assert_eq!(row(rows, "Dimensions"), Some("16 x 8 (0.0 MP)"));
        assert_eq!(row(rows, "Format"), Some("JPG"));
        assert!(rows.contains(&(String::new(), "EXIF".to_owned())));
        assert_eq!(row(rows, "Camera"), Some("Canon EOS R5"));
        assert_eq!(row(rows, "Lens"), Some("RF 50mm"));
        assert_eq!(row(rows, "Taken"), Some("2024-05-01 10:20:30"));
        assert_eq!(row(rows, "ISO"), Some("400"));
        assert_eq!(row(rows, "GPS"), Some("52.50000, -13.40000"));
        assert_eq!(row(rows, "Software"), Some("phewr test"));
        assert_eq!(row(rows, "Description"), Some("A test photo"));
        let focal = row(rows, "Focal length").unwrap();
        assert!(focal.ends_with("eq.)"), "focal: {focal}");
        for label in ["Exposure", "Aperture", "Flash", "Orientation"] {
            assert!(row(rows, label).is_some(), "missing {label}");
        }
    }

    #[test]
    fn camera_joins_make_and_model() {
        let both = exif_rows_for(&[ascii(Tag::Make, "Nikon"), ascii(Tag::Model, "Z 6")]);
        assert_eq!(row(&both, "Camera"), Some("Nikon Z 6"));

        let make = exif_rows_for(&[ascii(Tag::Make, "Nikon")]);
        assert_eq!(row(&make, "Camera"), Some("Nikon"));

        let model = exif_rows_for(&[ascii(Tag::Model, "Z 6")]);
        assert_eq!(row(&model, "Camera"), Some("Z 6"));

        let nikon = exif_rows_for(&[
            ascii(Tag::Make, "NIKON CORPORATION"),
            ascii(Tag::Model, "NIKON D850"),
        ]);
        assert_eq!(row(&nikon, "Camera"), Some("NIKON D850"), "one brand");
    }

    /// The pane shows no date that the status row refuses.
    #[test]
    fn taken_row_skips_an_unset_clock() {
        let zero = exif_rows_for(&[ascii(Tag::DateTimeOriginal, "0000:00:00 00:00:00")]);
        assert_eq!(row(&zero, "Taken"), None);
    }

    /// A TIFF above the cap gives no EXIF read, so no whole-file read.
    #[test]
    fn large_tiff_skips_the_exif_read() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), [b'I', b'I', 42, 0]).unwrap();
        file.as_file().set_len(MAX_EXIF_FILE_BYTES + 1).unwrap();
        assert!(starts_like_tiff(file.as_file()));
        assert!(read_exif(file.path()).is_none());
        std::fs::write(file.path(), b"\xff\xd8\xff\xe0").unwrap();
        assert!(!starts_like_tiff(file.as_file()));
    }

    #[test]
    fn focal_length_shows_existing_values() {
        let focal = exif_rows_for(&[rational(Tag::FocalLength, &[(35, 1)])]);
        let value = row(&focal, "Focal length").unwrap();
        assert!(!value.contains("eq."), "focal: {value}");

        let equivalent = exif_rows_for(&[short(Tag::FocalLengthIn35mmFilm, 28)]);
        assert_eq!(row(&equivalent, "Focal length"), Some("28 mm eq."));
    }

    #[test]
    fn exif_rows_skip_empty_fields() {
        let rows = exif_rows_for(&[
            ascii(Tag::DateTime, "2023:01:02 03:04:05"),
            ascii(Tag::ImageDescription, " "),
            rational(Tag::GPSLatitude, &[(52, 1), (30, 1)]),
            ascii(Tag::GPSLatitudeRef, "S"),
            rational(Tag::GPSLongitude, &[(13, 1), (24, 1), (0, 1)]),
        ]);
        assert_eq!(row(&rows, "Taken"), Some("2023-01-02 03:04:05"));
        assert_eq!(row(&rows, "Description"), None);
        assert_eq!(row(&rows, "GPS"), None);
        assert_eq!(row(&rows, "Camera"), None);
    }

    #[test]
    fn gps_reads_only_rational_coordinates() {
        let rows = exif_rows_for(&[
            ascii(Tag::GPSLatitude, "52"),
            rational(Tag::GPSLongitude, &[(13, 1), (24, 1), (0, 1)]),
            ascii(Tag::Software, "only software"),
        ]);
        assert_eq!(row(&rows, "GPS"), None);
        assert_eq!(row(&rows, "Software"), Some("only software"));

        let south_east = exif_rows_for(&[
            rational(Tag::GPSLatitude, &[(33, 1), (51, 1), (36, 1)]),
            ascii(Tag::GPSLatitudeRef, "S"),
            rational(Tag::GPSLongitude, &[(151, 1), (12, 1), (36, 1)]),
            ascii(Tag::GPSLongitudeRef, "E"),
        ]);
        assert_eq!(row(&south_east, "GPS"), Some("-33.86000, 151.21000"));
    }

    #[test]
    fn no_exif_gives_no_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plain.jpg");
        image::DynamicImage::new_rgb8(4, 4).save(&path).unwrap();
        assert!(exif_rows(&path).is_empty());
        assert!(exif_rows(&dir.path().join("missing.jpg")).is_empty());
    }

    #[cfg(any(feature = "turbo", all(feature = "sips", target_os = "macos")))]
    #[test]
    fn orientation_accepts_one_to_eight() {
        use tuilibr::pictures::decode::raster::orientation_from_bytes;
        let jpeg = |orientation: Option<u16>| {
            let mut bytes = Vec::new();
            let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut bytes);
            if let Some(orientation) = orientation {
                encoder
                    .set_exif_metadata(exif_block(&[short(Tag::Orientation, orientation)]))
                    .unwrap();
            }
            encoder
                .write_image(&[0; 4 * 4 * 3], 4, 4, ExtendedColorType::Rgb8)
                .unwrap();
            bytes
        };
        assert_eq!(orientation_from_bytes(&jpeg(Some(6))), Some(6));
        assert_eq!(orientation_from_bytes(&jpeg(Some(9))), None);
        assert_eq!(orientation_from_bytes(&jpeg(None)), None);
        assert_eq!(orientation_from_bytes(b"not a jpeg"), None);
    }

    #[test]
    fn png_without_exif_has_file_rows() {
        let file = tempfile::Builder::new().suffix(".png").tempfile().unwrap();
        image::DynamicImage::new_rgba8(12, 7)
            .save(file.path())
            .unwrap();
        let info = load(file.path());

        let dims = info
            .rows
            .iter()
            .find(|(label, _)| label == "Dimensions")
            .map(|(_, value)| value.clone())
            .unwrap();
        assert!(dims.starts_with("12 x 7"), "dims: {dims}");
        assert!(!info.rows.iter().any(|(_, value)| value == "EXIF"));
    }

    #[test]
    fn shows_tga_and_exr_dimensions() {
        let dir = tempfile::tempdir().unwrap();
        let tga = dir.path().join("a.tga");
        image::DynamicImage::new_rgb8(5, 3).save(&tga).unwrap();
        let exr = dir.path().join("a.exr");
        image::DynamicImage::new_rgb32f(4, 2).save(&exr).unwrap();
        let dims = |path: &Path| row(&load(path).rows, "Dimensions").map(str::to_owned);
        assert!(dims(&tga).unwrap().starts_with("5 x 3"));
        assert!(dims(&exr).unwrap().starts_with("4 x 2"));
    }

    #[cfg(all(feature = "sips", target_os = "macos"))]
    #[test]
    fn shows_psd_dimensions() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("a.png");
        image::DynamicImage::new_rgb8(6, 4).save(&png).unwrap();
        let psd = dir.path().join("a.psd");
        let status = std::process::Command::new("/usr/bin/sips")
            .args(["-s", "format", "psd"])
            .arg(&png)
            .arg("--out")
            .arg(&psd)
            .output()
            .unwrap()
            .status;
        assert!(status.success());
        let info = load(&psd);
        let dims = row(&info.rows, "Dimensions").unwrap();
        assert!(dims.starts_with("6 x 4"), "dims: {dims}");
    }

    /// `PHEWR_TEST_HEIC=/path/to/photo.heic`.
    #[cfg(feature = "heic")]
    #[test]
    #[ignore = "needs PHEWR_TEST_HEIC, a real photo"]
    fn decodes_heic_from_env() {
        use tuilibr::pictures::decode::{EmbeddedThumbnail, decode_image_with_hint};

        let Some(path) = decode::real_test_file("PHEWR_TEST_HEIC") else {
            return;
        };
        let path = path.as_path();
        let full =
            decode_image_with_hint(path, None, EmbeddedThumbnail::Deny).expect("full decode");
        assert!(full.width() > 0 && full.height() > 0);
        let thumb = decode_image_with_hint(path, Some((200, 200)), EmbeddedThumbnail::Deny)
            .expect("scaled decode");
        assert!(
            thumb.width() <= 200 && thumb.height() <= 200,
            "{}x{}",
            thumb.width(),
            thumb.height()
        );
        let dims = decode::libheif::libheif_dimensions(path).expect("dimensions");
        assert_eq!(dims, (full.width(), full.height()));
        let info = load(path);
        assert!(
            info.rows.iter().any(|(_, v)| v == "EXIF"),
            "rows: {:?}",
            info.rows
        );
    }

    /// Decode a real JPEG XL file: `PHEWR_TEST_JXL=/path/to/image.jxl`.
    #[cfg(feature = "jxl")]
    #[test]
    #[ignore = "needs PHEWR_TEST_JXL, a real JPEG XL file"]
    fn decodes_jxl_from_env() {
        use tuilibr::pictures::decode::jxl::dimensions;
        use tuilibr::pictures::decode::{EmbeddedThumbnail, decode_image_with_hint};

        let Some(path) = decode::real_test_file("PHEWR_TEST_JXL") else {
            return;
        };
        let path = path.as_path();
        let start = std::time::Instant::now();
        let full =
            decode_image_with_hint(path, None, EmbeddedThumbnail::Deny).expect("full decode");
        // clippy.toml allows output in tests.
        eprintln!("TIMING full decode {:?}", start.elapsed());
        for (name, box_px) in [("grid", (480, 270)), ("fullscreen", (2880, 1800))] {
            let start = std::time::Instant::now();
            tuilibr::pictures::resize::load_and_resize_px(path, box_px, EmbeddedThumbnail::Deny)
                .expect("box decode");
            eprintln!("TIMING {name} box {box_px:?} {:?}", start.elapsed());
        }
        assert_eq!(dimensions(path), Some((full.width(), full.height())));
        let thumb = tuilibr::pictures::resize::load_and_resize_px(
            path,
            (200, 200),
            EmbeddedThumbnail::Allow,
        )
        .expect("grid decode");
        assert!(thumb.width() <= 200 && thumb.height() <= 200);
        let info = load(path);
        assert!(
            info.rows.iter().any(|(label, _)| label == "Dimensions"),
            "rows: {:?}",
            info.rows
        );
    }

    #[test]
    fn zero_over_zero_gps_shows_no_row() {
        let rows = exif_rows_for(&[
            rational(Tag::GPSLatitude, &[(0, 0), (0, 1), (0, 1)]),
            ascii(Tag::GPSLatitudeRef, "N"),
            rational(Tag::GPSLongitude, &[(13, 1), (24, 1), (0, 1)]),
            ascii(Tag::GPSLongitudeRef, "E"),
        ]);
        assert_eq!(row(&rows, "GPS"), None);
    }

    #[test]
    fn relative_name_has_a_folder_row() {
        let info = load(Path::new("a.jpg"));
        let folder = info.rows.iter().find(|(label, _)| label == "Folder");
        assert!(
            folder.is_some_and(|(_, value)| !value.is_empty()),
            "{info:?}"
        );
    }
}
